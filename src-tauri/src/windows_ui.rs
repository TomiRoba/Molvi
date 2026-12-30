//! Окна и значок в трее.
use crate::{mark, sys};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

const ISLAND: (f64, f64) = (480.0, 170.0);
const MIXER_W: f64 = 380.0;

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

pub fn island(app: &App) -> tauri::Result<()> {
    let w = WebviewWindowBuilder::new(app, "island", WebviewUrl::App("island.html".into()))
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

/// Островок появляется сверху на том экране, где мышь. `buttons`: можно ли по нему нажимать.
pub fn show_island(app: &AppHandle, buttons: bool) {
    let Some(w) = app.get_webview_window("island") else { return };
    let at = app.cursor_position().unwrap_or_default();
    if let Some(m) = app.monitor_from_point(at.x, at.y).ok().flatten().or(app.primary_monitor().ok().flatten()) {
        let (a, k) = (m.work_area(), m.scale_factor());
        let _ = w.set_size(LogicalSize::new(ISLAND.0, ISLAND.1));
        let x = a.position.x as f64 + (a.size.width as f64 - ISLAND.0 * k) / 2.0;
        let _ = w.set_position(PhysicalPosition::new(x as i32, a.position.y));
    }
    let _ = w.set_ignore_cursor_events(!buttons);
    let _ = w.show();
}

pub fn toggle_mixer(app: &AppHandle, at: PhysicalPosition<f64>) {
    {
        let mut m = MIXER.lock().unwrap();
        // щелчок по значку уже увёл фокус и закрыл микшер: второй раз не открываем
        if m.1.is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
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
            .title("Громкость")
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
        let w2 = w.clone();
        w.on_window_event(move |e| {
            if let WindowEvent::Focused(false) = e {
                MIXER.lock().unwrap().1 = Some(Instant::now());
                let _ = w2.destroy();
            }
        });
    });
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
    let _ = w.set_size(PhysicalSize::new(ww as u32, hh as u32));
    let _ = w.set_position(PhysicalPosition::new(x as i32, y as i32));
    if !w.is_visible().unwrap_or(false) {
        let _ = w.show();
        let _ = w.set_focus();
    }
}
