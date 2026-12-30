//! Вставка текста туда, где стоит курсор: через буфер обмена, который потом возвращается как был.
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const CF_UNICODETEXT: u32 = 13;

struct Clip;
impl Clip {
    fn open() -> Option<Clip> {
        for _ in 0..20 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Clip);
            }
            sleep(Duration::from_millis(10));
        }
        None
    }

    unsafe fn put(&self, format: u32, data: &[u8]) {
        let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return };
        let p = GlobalLock(h) as *mut u8;
        if !p.is_null() {
            p.copy_from_nonoverlapping(data.as_ptr(), data.len());
            let _ = GlobalUnlock(h);
            let _ = SetClipboardData(format, Some(HANDLE(h.0)));
        }
    }

    unsafe fn put_text(&self, text: &str) {
        let b: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        self.put(CF_UNICODETEXT, &b);
    }

    unsafe fn save(&self) -> Vec<(u32, Vec<u8>)> {
        let (mut f, mut out) = (0, vec![]);
        loop {
            f = EnumClipboardFormats(f);
            if f == 0 {
                return out;
            }
            // Растры и метафайлы лежат не в общей памяти; Windows восстановит их из соседних форматов.
            if matches!(f, 2 | 3 | 9 | 14 | 0x80..=0x8f | 0x200..=0x3ff) {
                continue;
            }
            let Ok(h) = GetClipboardData(f) else { continue };
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h) as *const u8;
            if !p.is_null() {
                out.push((f, std::slice::from_raw_parts(p, GlobalSize(h)).to_vec()));
                let _ = GlobalUnlock(h);
            }
        }
    }
}
impl Drop for Clip {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn copy(text: &str) -> bool {
    let Some(c) = Clip::open() else { return false };
    unsafe {
        let _ = EmptyClipboard();
        c.put_text(text);
    }
    true
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } },
    }
}

fn send(keys: &[INPUT]) -> bool {
    unsafe { SendInput(keys, size_of::<INPUT>() as i32) == keys.len() as u32 }
}

fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// Клавиши сочетания могут быть ещё нажаты: Ctrl+Alt+V вместо Ctrl+V ничего не вставит.
fn release_modifiers() {
    let mods = [VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN];
    let t = Instant::now();
    while mods.iter().any(|&m| down(m)) && t.elapsed() < Duration::from_millis(700) {
        sleep(Duration::from_millis(10));
    }
    let held: Vec<INPUT> = mods.iter().filter(|&&m| down(m)).map(|&m| key(m, true)).collect();
    if !held.is_empty() {
        send(&held);
    }
}

pub fn insert(text: &str) -> bool {
    release_modifiers();
    let Some(c) = Clip::open() else { return false };
    let saved;
    unsafe {
        saved = c.save();
        let _ = EmptyClipboard();
        c.put_text(text);
        // чтобы надиктованное не оседало в журнале буфера обмена (Win+V) и облаке
        let mark = |n: PCWSTR, v: &[u8]| c.put(RegisterClipboardFormatW(n), v);
        mark(w!("ExcludeClipboardContentFromMonitorProcessing"), &[0; 4]);
        mark(w!("CanIncludeInClipboardHistory"), &[0; 4]);
        mark(w!("CanUploadToCloudClipboard"), &[0; 4]);
    }
    drop(c);
    let ours = unsafe { GetClipboardSequenceNumber() };
    let ok = send(&[key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)]);
    std::thread::spawn(move || {
        sleep(Duration::from_millis(600));
        // за это время человек мог скопировать что-то своё
        if unsafe { GetClipboardSequenceNumber() } != ours {
            return;
        }
        if let Some(c) = Clip::open() {
            unsafe {
                let _ = EmptyClipboard();
                for (f, d) in &saved {
                    c.put(*f, d);
                }
            }
        }
    });
    ok
}
