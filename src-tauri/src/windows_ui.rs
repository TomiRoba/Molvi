//! Окна и значок в трее.
use crate::{mark, sys};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const ISLAND: (f64, f64) = (480.0, 170.0);
/// Где может стоять островок; первое место обычное.
pub const PLACES: [&str; 6] = ["top", "top-left", "top-right", "bottom", "bottom-left", "bottom-right"];
const MIXER_W: f64 = 264.0;

/// Первые три отключает сам Tauri. Последнее нужно, чтобы страница рисовалась и в спрятанном окне.
/// У всех окон должно быть одинаково: у них общая папка WebView2.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion";

/// Микшер уже виден человеку.
static READY: AtomicBool = AtomicBool::new(false);

/// Середина значка в трее и время последнего закрытия микшера.
static MIXER: Mutex<(PhysicalPosition<f64>, Option<Instant>)> = Mutex::new((PhysicalPosition::new(0.0, 0.0), None));

pub fn tray(app: &App) -> tauri::Result<()> {
    TrayIconBuilder::with_id("tray")
        .icon(mark::idle(sys::light_taskbar()))
        .tooltip(&app.package_info().name)
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, rect, .. } = e {
                let app = tray.app_handle();
                match button {
                    MouseButton::Left => open_main(app),
                    MouseButton::Right => {
                        let (p, s) = (rect.position.to_physical::<f64>(1.0), rect.size.to_physical::<f64>(1.0));
                        toggle_mixer(app, PhysicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0));
                    }
                    _ => {}
                }
            }
        })
        .build(app)?;
    Ok(())
}

/// Скруглённые углы и тень средствами Windows 11: у тени Tauri без рамки окна по краям белая полоса.
fn round(w: &WebviewWindow) {
    use windows::Win32::Graphics::Dwm::*;
    if let Ok(h) = w.hwnd() {
        let h = windows::Win32::Foundation::HWND(h.0); // у Tauri своя версия этого типа
        let (corner, border) = (DWMWCP_ROUND, 0x0033_3333u32);
        unsafe {
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &border as *const _ as _, 4);
        }
    }
}

/// Окно создаётся в отдельном потоке: из обработчика событий Windows это приводит к зависанию.
pub fn open_main(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let w = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
            .data_directory(web_data())
            .additional_browser_args(BROWSER_ARGS)
            .title(&app.package_info().name)
            .inner_size(400.0, 620.0)
            .resizable(false)
            .maximizable(false)
            .decorations(false)
            .background_color(tauri::window::Color(0, 0, 0, 255))
            .center()
            .shadow(false)
            .visible(false)
            .build();
        if let Ok(w) = w {
            round(&w);
            let _ = w.show();
            let _ = w.set_focus();
        }
    });
}

/// Папка WebView2 для всех окон этого запуска.
static WEB_DATA: OnceLock<PathBuf> = OnceLock::new();

fn web_data() -> PathBuf {
    WEB_DATA.get().cloned().unwrap_or_default()
}

/// Первое окно. После сбоя или быстрого перезапуска зависший WebView2 прежней копии держит свою папку
/// и отвечает «ресурс занят», тогда берём соседнюю: ценного в них нет, всё своё программа хранит отдельно.
pub fn island(app: &App) -> tauri::Result<()> {
    let root = app.path().app_local_data_dir()?;
    let _ = std::fs::remove_dir_all(root.join("EBWebView")); // папка версии 0.1.0
    let mut n = 0;
    loop {
        let dir = root.join(format!("web{n}"));
        match island_in(app, dir.clone()) {
            Ok(()) => {
                let _ = WEB_DATA.set(dir);
                return Ok(());
            }
            Err(e) if n == 4 => return Err(e),
            Err(_e) => {
                #[cfg(feature = "testwav")]
                eprintln!("web{n}: {_e}");
                n += 1;
            }
        }
    }
}

fn island_in(app: &App, data: PathBuf) -> tauri::Result<()> {
    let w = WebviewWindowBuilder::new(app, "island", WebviewUrl::App("island.html".into()))
        .data_directory(data)
        .additional_browser_args(BROWSER_ARGS)
        .title(&app.package_info().name)
        .inner_size(ISLAND.0, ISLAND.1)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    w.set_ignore_cursor_events(true)
}

/// Островок появляется на том экране, где мышь, в выбранном месте. `buttons`: можно ли по нему нажимать.
pub fn show_island(app: &AppHandle, buttons: bool) {
    let Some(w) = app.get_webview_window("island") else { return };
    let at = app.cursor_position().unwrap_or_default();
    let place = app.state::<crate::Core>().settings.lock().unwrap().place.clone();
    let _ = app.emit_to("island", "place", &place);
    if let Some(m) = app.monitor_from_point(at.x, at.y).ok().flatten().or(app.primary_monitor().ok().flatten()) {
        let (a, k) = (m.work_area(), m.scale_factor());
        let _ = w.set_size(LogicalSize::new(ISLAND.0, ISLAND.1));
        let (free_x, free_y) = (a.size.width as f64 - ISLAND.0 * k, a.size.height as f64 - ISLAND.1 * k);
        let x = free_x * if place.ends_with("left") { 0.0 } else if place.ends_with("right") { 1.0 } else { 0.5 };
        let y = if place.starts_with("bottom") { free_y } else { 0.0 };
        let _ = w.set_position(PhysicalPosition::new(a.position.x + x as i32, a.position.y + y as i32));
    }
    let _ = w.set_ignore_cursor_events(!buttons);
    let _ = w.show();
}

pub fn toggle_mixer(app: &AppHandle, at: PhysicalPosition<f64>) {
    {
        let mut m = MIXER.lock().unwrap();
        // щелчок по значку уже увёл фокус и закрыл микшер: второй раз не открываем
        if m.1.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        m.0 = at;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if app.get_webview_window("mixer").is_some() {
            return;
        }
        let Ok(w) = WebviewWindowBuilder::new(&app, "mixer", WebviewUrl::App("mixer.html".into()))
            .data_directory(web_data())
            .additional_browser_args(BROWSER_ARGS)
            .title("Громкость")
            .background_color(tauri::window::Color(0, 0, 0, 255))
            .inner_size(MIXER_W, 300.0)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(false)
            .visible(false)
            .build()
        else {
            return;
        };
        round(&w);
        // Окно сразу «показано», но спрятано от глаз: так страница успевает целиком нарисоваться.
        READY.store(false, Relaxed);
        cloak(&w, true);
        let _ = w.show();
        close_when_left(&w);
    });
}

/// Закрывает микшер, когда щёлкнули мимо или перешли в другое окно. На события фокуса полагаться
/// нельзя: Windows присылает «фокус потерян» и тогда, когда он переходит внутрь самого окна.
fn close_when_left(w: &WebviewWindow) {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetWindowRect};
    let Ok(h) = w.hwnd() else { return };
    let h = windows::Win32::Foundation::HWND(h.0);
    let mut was_active = false;
    while w.app_handle().get_webview_window("mixer").is_some() {
        std::thread::sleep(Duration::from_millis(40));
        if !READY.load(Relaxed) {
            continue; // страница ещё собирается
        }
        let (mut c, mut r) = (POINT::default(), RECT::default());
        let (active, pressed) = unsafe {
            let _ = GetCursorPos(&mut c);
            let _ = GetWindowRect(h, &mut r);
            (GetForegroundWindow() == h, GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0)
        };
        let outside = c.x < r.left || c.x >= r.right || c.y < r.top || c.y >= r.bottom;
        if (pressed && outside) || (was_active && !active) {
            MIXER.lock().unwrap().1 = Some(Instant::now());
            let _ = w.destroy();
            return;
        }
        was_active |= active;
    }
}

/// Высоту знает страница: подгоняем окно и ставим над значком, у края рабочей области.
pub fn fit_mixer(app: &AppHandle, height: f64) {
    let Some(w) = app.get_webview_window("mixer") else { return };
    let at = MIXER.lock().unwrap().0;
    let Some(m) = app.monitor_from_point(at.x, at.y).ok().flatten().or(app.primary_monitor().ok().flatten()) else { return };
    let (a, k) = (m.work_area(), m.scale_factor());
    let gap = 12.0 * k;
    let (left, top) = (a.position.x as f64, a.position.y as f64);
    let (right, bottom) = (left + a.size.width as f64, top + a.size.height as f64);
    let (ww, hh) = (MIXER_W * k, (height * k).min(bottom - top - 2.0 * gap));
    let x = (at.x - ww / 2.0).clamp(left + gap, right - ww - gap);
    let y = if at.y < (top + bottom) / 2.0 { top + gap } else { bottom - hh - gap };
    // место и размер одним действием, иначе окно дёргается
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    if let Ok(h) = w.hwnd() {
        let h = windows::Win32::Foundation::HWND(h.0);
        let _ = unsafe { SetWindowPos(h, None, x as i32, y as i32, ww as i32, hh as i32, SWP_NOACTIVATE | SWP_NOZORDER) };
    }
}

fn cloak(w: &WebviewWindow, on: bool) {
    use windows::Win32::Graphics::Dwm::*;
    if let Ok(h) = w.hwnd() {
        let (h, v) = (windows::Win32::Foundation::HWND(h.0), on as i32);
        let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, &v as *const _ as _, 4) };
    }
}

/// Страница микшера нарисована целиком: показываем.
pub fn reveal_mixer(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("mixer") {
        cloak(&w, false);
        let _ = w.set_focus();
        READY.store(true, Relaxed);
    }
}
