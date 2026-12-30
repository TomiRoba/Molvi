//! cargo run --release -p engine --example bench -- файл.wav ...  (16 кГц, моно, 16 бит)
use std::time::Instant;

fn wav(p: &str) -> Vec<f32> {
    let b = std::fs::read(p).unwrap();
    let mut i = 12;
    loop {
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        if &b[i..i + 4] == b"data" {
            let end = (i + 8 + n).min(b.len());
            return b[i + 8..end].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        }
        i += 8 + n + (n & 1);
    }
}

fn main() {
    let t = Instant::now();
    let e = engine::Engine::load("models".as_ref(), "packs".as_ref()).unwrap();
    println!("загрузка {} мс, потоков {}", t.elapsed().as_millis(), engine::threads());
    for f in std::env::args().skip(1) {
        let a = wav(&f);
        let t = Instant::now();
        let Some(h) = e.hear(&a, "ru") else { println!("{f}: речи нет"); continue };
        let lid = t.elapsed().as_millis();
        let t = Instant::now();
        let text = e.transcribe(&a, &h.lang).unwrap();
        let asr = t.elapsed().as_millis();
        let t = Instant::now();
        let mut s = engine::Session::new(&e.main, if e.main.langs().contains(&h.lang.as_str()) { &h.lang } else { "en" }, Default::default()).unwrap();
        let mut l = engine::Live::default();
        let mut updates = 0;
        for c in a.chunks(1600) {
            updates += l.apply(&s.push(c)) as u32;
        }
        l.apply(&s.finish());
        println!("\n{} · {:.1} с · {} {:.2}{} · язык {lid} мс · текст {asr} мс · вживую {} мс, {updates} обновлений\n  итог:   {text}\n  вживую: {}",
            f.rsplit(['/', '\\']).next().unwrap(), a.len() as f32 / 16000.0, h.lang, h.p,
            h.missing.map_or(String::new(), |(p, c)| format!(" (предложить {c}: {})", p.id)), t.elapsed().as_millis(), l.text());
    }
}
