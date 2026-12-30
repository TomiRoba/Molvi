//! Распознавание речи: модели TinyASR, выбор языка и загрузка языковых пакетов.
pub mod packs;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub use tinyasr::{Event, Models, Options, Session, Transcription, Word};

pub const RATE: usize = 16_000;
/// Языки из коробки. Основная модель знает ещё украинский, но мы его не выбираем.
pub const BUILT_IN: [&str; 2] = ["ru", "en"];
/// Язык вне установленных предлагаем скачать только при уверенном ответе на достаточно длинной речи.
const OFFER_P: f32 = 0.85;
const OFFER_SPEECH: usize = RATE * 2;

pub fn gunzip(b: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(b.len() + b.len() / 4);
    flate2::read::GzDecoder::new(b).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn read_gz(p: &Path) -> Result<Vec<u8>, String> {
    gunzip(&std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)
}

fn load(p: &Path, vad: &[u8], threads: usize) -> Result<Models, String> {
    let asr = read_gz(p)?;
    let mut m = Models::load(tinyasr::Files { asr: &asr, vad })?;
    m.set_threads(threads);
    Ok(m)
}

/// Быстрые ядра процессора: больше четырёх потоков TinyASR почти не ускоряет.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4))
}

pub struct Heard {
    pub lang: String,
    pub p: f32,
    /// Пакет для языка, которого нет среди установленных.
    pub missing: Option<(&'static packs::Pack, String)>,
}

pub struct Engine {
    pub main: Arc<Models>,
    lid: tinyasr::lid::Model,
    vad: Vec<u8>,
    packs_dir: PathBuf,
    /// Последний использованный дополнительный пакет; остальные из памяти выгружаются.
    extra: Mutex<Option<(&'static str, Arc<Models>)>>,
}

pub fn pack_file(dir: &Path, p: &packs::Pack) -> PathBuf {
    dir.join(format!("{}.tzf.gz", p.id))
}

fn base(c: &str) -> &str {
    c.split(['-', '_']).next().unwrap_or(c)
}

impl Engine {
    pub fn load(models: &Path, packs_dir: &Path) -> Result<Engine, String> {
        let vad = read_gz(&models.join("silero_vad.onnx.gz"))?;
        let mut lid = tinyasr::lid::Model::from_bytes(&read_gz(&models.join("tinylid.bin.gz"))?)?;
        lid.set_vad(&vad)?;
        lid.set_threads(threads());
        let main = load(&models.join("en-ru-uk.tzf.gz"), &vad, threads())?;
        Ok(Engine { main: Arc::new(main), lid, vad, packs_dir: packs_dir.into(), extra: Mutex::new(None) })
    }

    pub fn installed(&self) -> Vec<&'static packs::Pack> {
        packs::PACKS.iter().filter(|p| pack_file(&self.packs_dir, p).exists()).collect()
    }

    /// Языки, из которых выбираем: свои и скачанные.
    pub fn langs(&self) -> Vec<&'static str> {
        BUILT_IN.iter().chain(self.installed().into_iter().flat_map(|p| p.langs)).copied().collect()
    }

    /// Кто говорит: язык среди установленных. `None`, если речи нет.
    /// `last` выручает на коротких фразах, где ответ неуверенный.
    pub fn hear(&self, audio: &[f32], last: &str) -> Option<Heard> {
        let speech = self.lid.speech(audio)?;
        if speech.is_empty() {
            return None;
        }
        let codes = self.langs();
        let probs = self.lid.predict_parallel(&speech, tinyasr::lid::Mode::Fast);
        let known = self.lid.restrict(&probs, &codes);
        let known = self.lid.top(&known, 200);
        let has = |c: &str| codes.iter().any(|k| base(k) == base(c));
        let (mut lang, mut p) = known.iter().find(|(c, _)| has(c)).map(|(c, p)| (c.to_string(), *p))?;
        let last = if has(last) { last } else { BUILT_IN[0] };
        if p < 0.7 {
            if let Some((c, q)) = known.iter().find(|(c, _)| base(c) == base(last)) {
                if *q > 0.2 {
                    (lang, p) = (c.to_string(), *q);
                }
            }
        }
        let missing = self.lid.top(&probs, 1).first().and_then(|(c, q)| {
            if has(c) || *q < OFFER_P || speech.len() < OFFER_SPEECH {
                return None;
            }
            packs::PACKS.iter().find(|k| k.langs.contains(&base(c))).map(|k| (k, c.to_string()))
        });
        Some(Heard { lang, p, missing })
    }

    pub fn models_for(&self, lang: &str) -> Result<Arc<Models>, String> {
        if BUILT_IN.contains(&base(lang)) {
            return Ok(self.main.clone());
        }
        let pack = self.installed().into_iter().find(|p| p.langs.contains(&base(lang))).ok_or("нет модели языка")?;
        let mut extra = self.extra.lock().unwrap();
        if let Some((id, m)) = &*extra {
            if *id == pack.id {
                return Ok(m.clone());
            }
        }
        let m = Arc::new(load(&pack_file(&self.packs_dir, pack), &self.vad, threads())?);
        *extra = Some((pack.id, m.clone()));
        Ok(m)
    }

    /// Точный проход по всей записи.
    pub fn transcribe(&self, audio: &[f32], lang: &str) -> Result<String, String> {
        let m = self.models_for(lang)?;
        let mut t = Transcription::new(&m, lang, tinyasr::DEFAULT_BEAM)?;
        t.push(audio);
        t.finish();
        let mut out = String::new();
        for piece in t {
            join(&mut out, &piece);
        }
        Ok(out.trim().to_string())
    }
}

pub fn join(out: &mut String, words: &[Word]) {
    for w in words {
        if !w.join && !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
}

/// Проверка скачанного пакета и атомарная запись на диск.
pub fn install_pack(dir: &Path, p: &packs::Pack, data: &[u8]) -> Result<(), String> {
    use sha1::Digest;
    let mut h = sha1::Sha1::new();
    h.update(format!("blob {}\0", data.len()));
    h.update(data);
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != p.git_sha1 {
        return Err("файл модели повреждён, попробуйте ещё раз".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let to = pack_file(dir, p);
    let tmp = to.with_extension("part");
    std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, &to)).map_err(|e| e.to_string())
}

/// Живой текст во время записи.
#[derive(Default)]
pub struct Live {
    pub done: String,
    pub open: String,
}

impl Live {
    pub fn apply(&mut self, events: &[Event]) -> bool {
        let mut changed = false;
        for e in events {
            match e {
                Event::Commit(w) => join(&mut self.done, w),
                Event::Replace(w) => {
                    self.done.clear();
                    join(&mut self.done, w)
                }
                Event::Partial { open, tail } => {
                    self.open.clear();
                    join(&mut self.open, open);
                    join(&mut self.open, tail)
                }
                Event::Eou { .. } => continue,
            }
            changed = true;
        }
        changed
    }

    pub fn text(&self) -> String {
        format!("{} {}", self.done, self.open).trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, join: bool) -> Word {
        Word { text: t.into(), start: 0.0, end: 0.0, join }
    }

    #[test]
    fn live_text_joins_and_replaces() {
        let mut l = Live::default();
        l.apply(&[Event::Partial { open: vec![w("Привет", false)], tail: vec![w("мир", false)] }]);
        assert_eq!(l.text(), "Привет мир");
        l.apply(&[Event::Commit(vec![w("Привет,", false), w("мир.", false)]), Event::Partial { open: vec![], tail: vec![] }]);
        assert_eq!(l.text(), "Привет, мир.");
    }

    #[test]
    fn damaged_pack_is_refused() {
        let d = std::env::temp_dir().join("molvi-test-pack");
        assert!(install_pack(&d, &packs::PACKS[0], b"junk").is_err());
        assert!(!pack_file(&d, &packs::PACKS[0]).exists());
    }

    #[test]
    fn only_russian_and_english_out_of_the_box() {
        let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models");
        let e = Engine::load(&models, Path::new("no-packs")).unwrap();
        assert_eq!(e.langs(), ["ru", "en"]);
        assert!(BUILT_IN.iter().all(|l| e.main.langs().contains(l)));
        assert!(packs::PACKS.iter().all(|p| !p.langs.contains(&"uk")));
        // язык, запомненный прошлой версией, больше не подходит: вызывающий вернётся к русскому
        assert!(e.models_for("uk").is_err() && e.models_for("ru").is_ok());
    }

    #[test]
    fn every_pack_language_has_a_name() {
        for p in packs::PACKS {
            for l in p.langs {
                assert_ne!(packs::name(l), "неизвестный", "{l}");
            }
        }
    }
}
