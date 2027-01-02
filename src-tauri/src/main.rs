#![windows_subsystem = "windows"]
mod audio;
mod mark;
mod mixer;
mod paste;
mod sys;
mod windows_ui;

use engine::{packs, Engine, Live, Session};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_updater::UpdaterExt;

const HOTKEY: &str = "Ctrl+Space";
/// Пока запущен Handy, Ctrl+Space принадлежит ему.
const HOTKEY_NEAR_HANDY: &str = "Ctrl+Alt+Space";
const HISTORY: usize = 5;
/// Нажатие короче этого включает запись до следующего нажатия, длиннее — запись, пока держат.
const TAP: Duration = Duration::from_millis(350);
const MAX_SECONDS: usize = 10 * 60;
/// Модель занимает больше ста мегабайт памяти, а загружается за треть секунды.
const UNLOAD_AFTER: Duration = Duration::from_secs(180);

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    hotkey: String,
    mic: Option<String>,
    auto_update: bool,
    last_lang: String,
    /// Место островка, одно из `windows_ui::PLACES`.
    place: String,
    /// Языки, для которых просили больше не предлагать модель.
    declined: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { hotkey: HOTKEY.into(), mic: None, auto_update: true, last_lang: "ru".into(), place: windows_ui::PLACES[0].into(), declined: vec![] }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: u64,
    text: String,
    lang: String,
    at: u64,
}

#[derive(Clone)]
struct Take {
    stop: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    started: Instant,
    latched: bool,
}

enum Phase {
    Idle,
    Recording(Take),
    Working,
}

struct Core {
    data: PathBuf,
    settings: Mutex<Settings>,
    history: Mutex<Vec<Entry>>,
    engine: Mutex<Option<Arc<Engine>>>,
    phase: Mutex<Phase>,
    used: Mutex<Instant>,
    /// Растёт с каждой сменой вида островка, чтобы старый таймер не спрятал новый показ.
    scene: AtomicU64,
    level: AtomicU32,
    /// Работающее сейчас сочетание; пусто, если его не удалось занять.
    active: Mutex<String>,
    capturing: AtomicBool,
    /// Речь на языке без модели ждёт её загрузки.
    pending: Mutex<Option<(String, Vec<f32>)>>,
    downloads: Mutex<Vec<&'static str>>,
    update: Mutex<Option<String>>,
}

type Res<T> = Result<T, String>;

fn text_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn load<T: serde::de::DeserializeOwned + Default>(p: PathBuf) -> T {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(p: PathBuf, v: &impl Serialize) {
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap()).is_ok() {
        let _ = std::fs::rename(tmp, p);
    }
}

impl Core {
    fn engine(&self, app: &AppHandle) -> Res<Arc<Engine>> {
        *self.used.lock().unwrap() = Instant::now();
        let mut e = self.engine.lock().unwrap();
        if let Some(e) = &*e {
            return Ok(e.clone());
        }
        let models = app.path().resource_dir().map_err(text_err)?.join("models");
        let new = Arc::new(Engine::load(&models, &self.data.join("packs"))?);
        *e = Some(new.clone());
        Ok(new)
    }

    fn edit(&self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.settings.lock().unwrap();
        f(&mut s);
        save(self.data.join("settings.json"), &*s);
    }

    fn remember(&self, app: &AppHandle, text: &str, lang: &str) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut h = self.history.lock().unwrap();
        h.insert(0, Entry { id: now.as_millis() as u64, text: text.into(), lang: packs::name(lang).into(), at: now.as_secs() });
        h.truncate(HISTORY);
        save(self.data.join("history.json"), &*h);
        drop(h);
        changed(app);
    }
}

fn changed(app: &AppHandle) {
    let _ = app.emit_to("main", "changed", ());
}

// ---------- островок ----------

fn scene(app: &AppHandle, name: &str, text: &str) -> u64 {
    let _ = app.emit_to("island", "scene", json!({ "name": name, "text": text }));
    app.state::<Core>().scene.fetch_add(1, Relaxed) + 1
}

/// Прячет островок, если за это время он не понадобился снова.
fn hide_later(app: &AppHandle, scene_id: u64, after: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(after));
        if app.state::<Core>().scene.load(Relaxed) != scene_id {
            return;
        }
        let id = scene(&app, "hidden", "");
        std::thread::sleep(Duration::from_millis(450));
        if app.state::<Core>().scene.load(Relaxed) == id {
            if let Some(w) = app.get_webview_window("island") {
                let _ = w.hide();
            }
        }
    });
}

fn say(app: &AppHandle, name: &str, text: &str, ms: u64) {
    windows_ui::show_island(app, false);
    let id = scene(app, name, text);
    hide_later(app, id, ms);
}

// ---------- диктовка ----------

fn press(app: &AppHandle) {
    let core = app.state::<Core>();
    let mut ph = core.phase.lock().unwrap();
    match &*ph {
        Phase::Idle => {
            let take = Take { stop: Default::default(), cancel: Default::default(), started: Instant::now(), latched: false };
            *ph = Phase::Recording(take.clone());
            let app = app.clone();
            std::thread::spawn(move || {
                dictate(&app, take);
                *app.state::<Core>().phase.lock().unwrap() = Phase::Idle;
            });
        }
        Phase::Recording(t) if t.latched => t.stop.store(true, Relaxed),
        _ => {}
    }
    let _ = app.emit_to("main", "key", true);
}

fn release(app: &AppHandle) {
    if let Phase::Recording(t) = &mut *app.state::<Core>().phase.lock().unwrap() {
        if t.started.elapsed() < TAP {
            t.latched = true;
        } else {
            t.stop.store(true, Relaxed);
        }
    }
    let _ = app.emit_to("main", "key", false);
}

fn cancel(app: &AppHandle) {
    if let Phase::Recording(t) = &*app.state::<Core>().phase.lock().unwrap() {
        t.cancel.store(true, Relaxed);
        t.stop.store(true, Relaxed);
    }
}

fn dictate(app: &AppHandle, take: Take) {
    let core = app.state::<Core>();
    core.level.store(0, Relaxed);
    windows_ui::show_island(app, false);
    scene(app, "listen", "");
    animate_tray(app, take.stop.clone());
    let esc: Shortcut = "Escape".parse().unwrap();
    let esc_ok = app.global_shortcut().on_shortcut(esc, |app, _, e| if e.state == ShortcutState::Pressed { cancel(app) }).is_ok();
    let r = listen(app, &take);
    take.stop.store(true, Relaxed);
    if esc_ok {
        let _ = app.global_shortcut().unregister(esc);
    }
    if take.cancel.load(Relaxed) {
        return hide_later(app, scene(app, "listen", ""), 0);
    }
    *core.phase.lock().unwrap() = Phase::Working;
    match r.and_then(|(audio, engine)| finish(app, audio, &engine)) {
        Ok(()) => {}
        Err(e) => say(app, "error", &e, 3500),
    }
    *core.used.lock().unwrap() = Instant::now();
}

/// Запись с живым текстом. Возвращает весь звук.
fn listen(app: &AppHandle, take: &Take) -> Res<(Vec<f32>, Arc<Engine>)> {
    let core = app.state::<Core>();
    let (tx, rx) = mpsc::channel::<Vec<f32>>();
    let (stop, app2, mic) = (take.stop.clone(), app.clone(), core.settings.lock().unwrap().mic.clone());
    let rec = std::thread::spawn(move || {
        let (mut sum, mut n, mut level) = (0.0f32, 0usize, 0.0f32);
        let sink = |x: &[f32]| {
            for v in x {
                sum += v * v;
                n += 1;
                if n == 640 {
                    // громкость речи примерно от -50 до -14 дБ растягиваем на 0..1
                    let db = 10.0 * (sum / n as f32 + 1e-9).log10();
                    let now = ((db + 50.0) / 36.0).clamp(0.0, 1.0);
                    level = if now > level { now } else { level * 0.8 + now * 0.2 };
                    app2.state::<Core>().level.store(level.to_bits(), Relaxed);
                    let _ = app2.emit_to("island", "level", level);
                    (sum, n) = (0.0, 0);
                }
            }
            let _ = tx.send(x.to_vec());
        };
        #[cfg(feature = "testwav")]
        if let Ok(p) = std::env::var("MOLVI_TEST_WAV") {
            return play_file(&p, &stop, sink);
        }
        audio::capture(mic.as_deref(), &stop, sink).map_err(|_| "Микрофон недоступен. Проверьте его и доступ к нему в параметрах Windows.".to_string())
    });

    // загрузка модели идёт уже во время записи, звук копится в канале
    let engine = core.engine(app)?;
    let mut lang = core.settings.lock().unwrap().last_lang.clone();
    let mut buf: Vec<f32> = vec![];
    let mut checks = [1.6f32, 4.0].into_iter().peekable();
    'lang: loop {
        let m = engine.models_for(&lang).or_else(|_| {
            lang = "ru".into();
            engine.models_for(&lang)
        })?;
        let mut s = Session::new(&m, &lang, Default::default())?;
        let mut live = Live::default();
        if !buf.is_empty() {
            live.apply(&s.push(&buf));
        }
        while let Ok(first) = rx.recv() {
            let from = buf.len();
            buf.extend(first);
            buf.extend(rx.try_iter().flatten());
            if live.apply(&s.push(&buf[from..])) {
                let _ = app.emit_to("island", "text", live.text());
            }
            if buf.len() > MAX_SECONDS * engine::RATE {
                take.stop.store(true, Relaxed);
            }
            if take.stop.load(Relaxed) {
                break; // остальное заберёт итоговый проход
            }
            if checks.peek().is_some_and(|c| buf.len() as f32 > c * engine::RATE as f32) {
                checks.next();
                if let Some(h) = engine.hear(&buf, &lang) {
                    if h.lang != lang && h.missing.is_none() {
                        lang = h.lang;
                        continue 'lang;
                    }
                }
            }
        }
        break;
    }
    take.stop.store(true, Relaxed);
    let r = rec.join().map_err(|_| "Запись прервалась")?;
    buf.extend(rx.try_iter().flatten());
    r?;
    Ok((buf, engine))
}

#[cfg(feature = "testwav")]
fn play_file(p: &str, stop: &AtomicBool, mut sink: impl FnMut(&[f32])) -> Res<()> {
    let b = std::fs::read(p).map_err(text_err)?;
    let pcm: Vec<f32> = b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
    let t = Instant::now();
    for (i, c) in pcm.chunks(320).enumerate() {
        if stop.load(Relaxed) {
            return Ok(());
        }
        sink(c);
        std::thread::sleep((Duration::from_millis(20) * i as u32).saturating_sub(t.elapsed()));
    }
    while !stop.load(Relaxed) {
        sink(&[0.0; 320]);
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn finish(app: &AppHandle, audio: Vec<f32>, engine: &Engine) -> Res<()> {
    let core = app.state::<Core>();
    scene(app, "think", "");
    let last = core.settings.lock().unwrap().last_lang.clone();
    let Some(h) = engine.hear(&audio, &last) else {
        say(app, "empty", "Не услышал речи", 1600);
        return Ok(());
    };
    let text = engine.transcribe(&audio, &h.lang)?;
    let declined = core.settings.lock().unwrap().declined.clone();
    if let Some((pack, code)) = h.missing.filter(|(_, c)| !declined.contains(c)) {
        // Текст чужой моделью почти наверняка бессмыслица: не вставляем, но в истории оставляем.
        if !text.is_empty() {
            core.remember(app, &text, &h.lang);
        }
        *core.pending.lock().unwrap() = Some((code.clone(), audio));
        windows_ui::show_island(app, true);
        let offer = json!({ "pack": pack.id, "code": code, "name": packs::name(&code), "mb": (pack.size + 500_000) / 1_000_000 });
        let id = scene(app, "offer", &offer.to_string());
        hide_later(app, id, 12_000);
        return Ok(());
    }
    if text.is_empty() {
        say(app, "empty", "Не удалось разобрать слова", 1600);
        return Ok(());
    }
    // пробел в конце, чтобы следующая фраза не прилипла
    let ok = paste::insert(&format!("{text} "));
    core.remember(app, &text, &h.lang);
    core.edit(|s| s.last_lang = h.lang.clone());
    if ok {
        say(app, "done", &text, 700);
    } else {
        say(app, "error", "Не получилось вставить. Текст остался в истории.", 3500);
    }
    Ok(())
}

// ---------- трей ----------

fn set_tray(app: &AppHandle, icon: tauri::image::Image<'static>) {
    if let Some(t) = app.tray_by_id("tray") {
        let _ = t.set_icon(Some(icon));
    }
}

fn animate_tray(app: &AppHandle, stop: Arc<AtomicBool>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let core = app.state::<Core>();
        let (light, t) = (sys::light_taskbar(), Instant::now());
        loop {
            let s = t.elapsed().as_secs_f32();
            // Esc может быть занят другой программой, тогда следим за клавишей сами
            if sys::escape_down() {
                cancel(&app);
            }
            if !stop.load(Relaxed) {
                set_tray(&app, mark::listening(f32::from_bits(core.level.load(Relaxed)), s, light));
            } else if matches!(*core.phase.lock().unwrap(), Phase::Idle) {
                break;
            } else {
                set_tray(&app, mark::thinking(s, light));
            }
            std::thread::sleep(Duration::from_millis(70));
        }
        set_tray(&app, mark::idle(light));
    });
}

// ---------- сочетание клавиш ----------

fn wanted_hotkey(core: &Core) -> String {
    let own = core.settings.lock().unwrap().hotkey.clone();
    let same = own.parse::<Shortcut>().ok() == HOTKEY.parse::<Shortcut>().ok();
    if same && sys::handy_running() { HOTKEY_NEAR_HANDY.into() } else { own }
}

fn apply_hotkey(app: &AppHandle) {
    let core = app.state::<Core>();
    if core.capturing.load(Relaxed) || !matches!(*core.phase.lock().unwrap(), Phase::Idle) {
        return;
    }
    let want = wanted_hotkey(&core);
    let mut active = core.active.lock().unwrap();
    if *active == want {
        return;
    }
    let gs = app.global_shortcut();
    if let Ok(old) = active.parse::<Shortcut>() {
        let _ = gs.unregister(old);
    }
    let ok = want.parse::<Shortcut>().is_ok_and(|k| {
        gs.on_shortcut(k, |app, _, e| match e.state {
            ShortcutState::Pressed => press(app),
            ShortcutState::Released => release(app),
        })
        .is_ok()
    });
    let new = if ok { want } else { String::new() };
    let differs = *active != new;
    *active = new;
    drop(active);
    if differs {
        changed(app);
    }
}

// ---------- команды окон ----------

#[tauri::command(async)]
fn state(app: AppHandle, core: State<Core>) -> Value {
    let s = core.settings.lock().unwrap().clone();
    let downloads = core.downloads.lock().unwrap().clone();
    let packs: Vec<Value> = packs::PACKS
        .iter()
        .map(|p| {
            json!({ "id": p.id, "mb": (p.size + 500_000) / 1_000_000, "names": p.langs.iter().map(|l| packs::name(l)).collect::<Vec<_>>(),
                "installed": engine::pack_file(&core.data.join("packs"), p).exists(), "loading": downloads.contains(&p.id) })
        })
        .collect();
    let name = &app.package_info().name;
    json!({
        "name": name, "version": app.package_info().version.to_string(),
        "hotkey": s.hotkey, "active": *core.active.lock().unwrap(), "handy": sys::handy_running(),
        "mic": s.mic, "mics": audio::microphones(), "autostart": sys::autostart(name), "autoUpdate": s.auto_update, "place": s.place,
        "update": *core.update.lock().unwrap(), "history": *core.history.lock().unwrap(), "packs": packs,
    })
}

#[tauri::command(async)]
fn set_hotkey(app: AppHandle, core: State<Core>, keys: String) -> Res<()> {
    keys.parse::<Shortcut>().map_err(|_| "Такое сочетание не подходит")?;
    core.edit(|s| s.hotkey = keys);
    core.capturing.store(false, Relaxed);
    apply_hotkey(&app);
    if core.active.lock().unwrap().is_empty() { Err("Это сочетание занято другой программой".into()) } else { Ok(()) }
}

/// На время выбора нового сочетания старое отпускаем, иначе окно не увидит нажатий.
#[tauri::command(async)]
fn capture_hotkey(app: AppHandle, core: State<Core>, on: bool) {
    core.capturing.store(on, Relaxed);
    if on {
        let old = std::mem::take(&mut *core.active.lock().unwrap());
        if let Ok(k) = old.parse::<Shortcut>() {
            let _ = app.global_shortcut().unregister(k);
        }
    } else {
        apply_hotkey(&app);
    }
}

#[tauri::command(async)]
fn set_mic(core: State<Core>, id: Option<String>) {
    core.edit(|s| s.mic = id);
}

#[tauri::command(async)]
fn set_autostart(app: AppHandle, on: bool) -> Res<()> {
    sys::set_autostart(&app.package_info().name, on)
}

#[tauri::command(async)]
fn set_auto_update(core: State<Core>, on: bool) {
    core.edit(|s| s.auto_update = on);
}

/// Сохраняет место островка и на секунду показывает его там.
#[tauri::command(async)]
fn set_place(app: AppHandle, core: State<Core>, place: String) {
    if !windows_ui::PLACES.contains(&place.as_str()) {
        return;
    }
    core.edit(|s| s.place = place);
    if matches!(*core.phase.lock().unwrap(), Phase::Idle) {
        say(&app, "empty", "Островок теперь здесь", 1300);
    }
}

#[tauri::command(async)]
fn copy(text: String) -> bool {
    paste::copy(&text)
}

#[tauri::command(async)]
fn forget(app: AppHandle, core: State<Core>, id: Option<u64>) {
    let mut h = core.history.lock().unwrap();
    h.retain(|e| id.is_some_and(|id| e.id != id));
    save(core.data.join("history.json"), &*h);
    drop(h);
    changed(&app);
}

#[tauri::command]
async fn pack_download(app: AppHandle, id: String) -> Res<()> {
    let pack = packs::PACKS.iter().find(|p| p.id == id).ok_or("нет такой модели")?;
    let core = app.state::<Core>();
    {
        let mut d = core.downloads.lock().unwrap();
        if d.contains(&pack.id) {
            return Ok(());
        }
        d.push(pack.id);
    }
    changed(&app);
    let from_island = core.pending.lock().unwrap().as_ref().is_some_and(|(c, _)| pack.langs.iter().any(|l| c.starts_with(l)));
    if from_island {
        windows_ui::show_island(&app, false);
        scene(&app, "download", packs::name(pack.langs[0]));
    }
    let r = fetch_pack(&app, pack).await;
    core.downloads.lock().unwrap().retain(|x| *x != pack.id);
    changed(&app);
    if from_island {
        let app = app.clone();
        let r = r.clone();
        std::thread::spawn(move || {
            let done = r.and_then(|_| {
                let core = app.state::<Core>();
                let Some((code, audio)) = core.pending.lock().unwrap().take() else { return Ok(()) };
                let text = core.engine(&app)?.transcribe(&audio, &code)?;
                paste::copy(&text);
                core.remember(&app, &text, &code);
                core.edit(|s| s.last_lang = code);
                Ok(())
            });
            match done {
                Ok(()) => say(&app, "done", "Готово, текст скопирован", 2500),
                Err(e) => say(&app, "error", &e, 3500),
            }
        });
    }
    r
}

async fn fetch_pack(app: &AppHandle, pack: &'static packs::Pack) -> Res<()> {
    let no_net = |_| "Не удалось скачать модель. Проверьте интернет.".to_string();
    let url = format!("{}{}.tzf.gz", packs::SOURCE, pack.id);
    let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30)).build().map_err(text_err)?;
    let mut r = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(no_net)?;
    let mut data = Vec::with_capacity(pack.size as usize);
    let mut shown = 0;
    while let Some(c) = r.chunk().await.map_err(no_net)? {
        data.extend_from_slice(&c);
        if data.len() as u64 > pack.size {
            break; // дальше не сойдётся контрольная сумма
        }
        let pct = data.len() as u64 * 100 / pack.size;
        if pct != shown {
            shown = pct;
            let _ = app.emit("pack", json!({ "id": pack.id, "pct": pct }));
        }
    }
    engine::install_pack(&app.state::<Core>().data.join("packs"), pack, &data)
}

#[tauri::command(async)]
fn pack_delete(app: AppHandle, core: State<Core>, id: String) -> Res<()> {
    let pack = packs::PACKS.iter().find(|p| p.id == id).ok_or("нет такой модели")?;
    std::fs::remove_file(engine::pack_file(&core.data.join("packs"), pack)).map_err(text_err)?;
    changed(&app);
    Ok(())
}

#[tauri::command(async)]
fn pack_decline(app: AppHandle, core: State<Core>, code: String) {
    core.edit(|s| s.declined.push(code));
    *core.pending.lock().unwrap() = None;
    windows_ui::show_island(&app, false);
    let id = core.scene.load(Relaxed);
    hide_later(&app, id, 0);
}

#[tauri::command(async)]
fn mixer_state() -> Res<Vec<mixer::Device>> {
    mixer::state().map_err(text_err)
}

#[tauri::command(async)]
fn mixer_set(device: String, app: Option<String>, volume: Option<f32>, muted: Option<bool>) -> Res<()> {
    mixer::set(&device, app.as_deref(), volume, muted).map_err(text_err)
}

#[tauri::command(async)]
fn mixer_default(device: String) -> Res<()> {
    mixer::set_default(&device).map_err(text_err)
}

#[tauri::command(async)]
fn mixer_icon(path: String) -> Option<String> {
    mixer::icon(&path)
}

#[tauri::command(async)]
fn mixer_fit(app: AppHandle, height: f64) {
    windows_ui::fit_mixer(&app, height);
}

#[tauri::command(async)]
fn mixer_ready(app: AppHandle) {
    windows_ui::reveal_mixer(&app);
}

#[tauri::command(async)]
fn open_main(app: AppHandle) {
    windows_ui::open_main(&app);
}

/// window.close() в странице закрывает только страницу, а окно остаётся чёрным.
#[tauri::command(async)]
fn close_window(window: tauri::WebviewWindow) -> Res<()> {
    window.destroy().map_err(text_err)
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

// ---------- обновления ----------

async fn find_update(app: &AppHandle) -> Res<Option<tauri_plugin_updater::Update>> {
    let u = app.updater().map_err(text_err)?.check().await.map_err(|_| "Не удалось проверить обновления")?;
    *app.state::<Core>().update.lock().unwrap() = u.as_ref().map(|u| u.version.clone());
    changed(app);
    Ok(u)
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Res<bool> {
    Ok(find_update(&app).await?.is_some())
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Res<()> {
    let u = find_update(&app).await?.ok_or("Уже стоит последняя версия")?;
    u.download_and_install(|_, _| {}, || {}).await.map_err(|_| "Не удалось установить обновление".into())
}

/// Сама ставит обновление, только когда программой не пользуются.
async fn auto_update(app: AppHandle) {
    let core = app.state::<Core>();
    if !core.settings.lock().unwrap().auto_update {
        return;
    }
    let Ok(Some(u)) = find_update(&app).await else { return };
    let Ok(bytes) = u.download(|_, _| {}, || {}).await else { return };
    let quiet = matches!(*core.phase.lock().unwrap(), Phase::Idle)
        && core.used.lock().unwrap().elapsed() > Duration::from_secs(60)
        && core.downloads.lock().unwrap().is_empty()
        && app.get_webview_window("main").is_none()
        && app.get_webview_window("mixer").is_none();
    if quiet {
        let _ = u.install(bytes);
    }
}

// ---------- запуск ----------

fn background(app: AppHandle) {
    let mut light = sys::light_taskbar();
    let mut next_update = Instant::now() + Duration::from_secs(90);
    loop {
        std::thread::sleep(Duration::from_secs(3));
        apply_hotkey(&app);
        let core = app.state::<Core>();
        let idle = matches!(*core.phase.lock().unwrap(), Phase::Idle);
        let now = sys::light_taskbar();
        if idle && now != light {
            light = now;
            set_tray(&app, mark::idle(light));
        }
        if idle && core.used.lock().unwrap().elapsed() > UNLOAD_AFTER {
            core.engine.lock().unwrap().take();
        }
        if Instant::now() > next_update {
            next_update = Instant::now() + Duration::from_secs(3 * 3600);
            tauri::async_runtime::spawn(auto_update(app.clone()));
        }
    }
}

fn main() {
    let hidden = std::env::args().any(|a| a == "--hidden");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| windows_ui::open_main(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            state, set_hotkey, capture_hotkey, set_mic, set_autostart, set_auto_update, set_place, copy, forget, pack_download, pack_delete,
            pack_decline, mixer_state, mixer_set, mixer_default, mixer_icon, mixer_fit, mixer_ready, open_main, close_window, quit, check_update, install_update
        ])
        .setup(move |app| {
            let data = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data)?;
            app.manage(Core {
                settings: Mutex::new(load(data.join("settings.json"))),
                history: Mutex::new(load(data.join("history.json"))),
                data,
                engine: Mutex::new(None),
                phase: Mutex::new(Phase::Idle),
                used: Mutex::new(Instant::now()),
                scene: AtomicU64::new(0),
                level: AtomicU32::new(0),
                active: Mutex::new(String::new()),
                capturing: AtomicBool::new(false),
                pending: Mutex::new(None),
                downloads: Mutex::new(vec![]),
                update: Mutex::new(None),
            });
            windows_ui::tray(app)?;
            windows_ui::island(app)?;
            let h = app.handle().clone();
            apply_hotkey(&h);
            std::thread::spawn(move || {
                if let Err(e) = h.state::<Core>().engine(&h) {
                    say(&h, "error", &format!("Модель не загрузилась: {e}"), 6000);
                }
                background(h);
            });
            #[cfg(feature = "testwav")]
            if std::env::var("MOLVI_TEST_MIXER").is_ok() {
                windows_ui::toggle_mixer(app.handle(), tauri::PhysicalPosition::new(1800.0, 1050.0));
            }
            #[cfg(feature = "testwav")]
            if std::env::var("MOLVI_TEST_CLOSE").is_ok() {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    for round in 1..=3 {
                        windows_ui::open_main(&h);
                        std::thread::sleep(Duration::from_secs(2));
                        let w = h.get_webview_window("main").expect("окно не открылось");
                        let title = w.title();
                        let _ = w.eval("document.getElementById('close').click()");
                        std::thread::sleep(Duration::from_millis(700));
                        eprintln!("round {round}: opened {title:?}, closed {}", h.get_webview_window("main").is_none());
                    }
                });
            }
            #[cfg(feature = "testwav")]
            if std::env::var("MOLVI_TEST_PLACE").is_ok() {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    for p in windows_ui::PLACES {
                        set_place(h.clone(), h.state(), p.into());
                        std::thread::sleep(Duration::from_millis(900));
                        let w = h.get_webview_window("island").unwrap();
                        let _ = w.eval("document.title=JSON.stringify(document.getElementById('island').getBoundingClientRect())+document.getElementById('island').dataset.at");
                        eprintln!("{p}: {:?} {:?} {:?}", w.outer_position(), w.outer_size(), w.is_visible());
                    }
                });
            }
            if !hidden {
                windows_ui::open_main(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("не удалось запустить приложение")
        .run(|_, e| {
            // окна закрываются, программа остаётся в трее
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = e {
                api.prevent_exit();
            }
        });
}
