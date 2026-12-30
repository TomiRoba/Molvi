//! Громкость устройств и отдельных приложений.
use crate::audio::{com, device_id, device_name, devices, enumerator};
use base64::Engine as _;
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;
use windows::core::{Interface, Result, GUID, HRESULT, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

#[derive(Serialize)]
pub struct App {
    /// Путь программы; у системных звуков пустой.
    key: String,
    name: String,
    volume: f32,
    muted: bool,
    peak: f32,
}

#[derive(Serialize)]
pub struct Device {
    id: String,
    name: String,
    default: bool,
    volume: f32,
    muted: bool,
    peak: f32,
    apps: Vec<App>,
}

fn exe_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// Понятное имя программы из описания файла, иначе имя самого файла.
fn friendly(path: &str) -> String {
    static CACHE: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap();
    let cache = cache.get_or_insert_with(HashMap::new);
    if let Some(n) = cache.get(path) {
        return n.clone();
    }
    let stem = std::path::Path::new(path).file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let n = description(path).filter(|s| !s.trim().is_empty()).unwrap_or(stem);
    cache.insert(path.into(), n.clone());
    n
}

fn description(path: &str) -> Option<String> {
    unsafe {
        let p = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&p, None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(&p, None, size, buf.as_mut_ptr() as _).ok()?;
        let (mut ptr, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        if !VerQueryValueW(buf.as_ptr() as _, &HSTRING::from("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let t = *(ptr as *const [u16; 2]);
        let q = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", t[0], t[1]));
        if !VerQueryValueW(buf.as_ptr() as _, &q, &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len as usize - 1)))
    }
}

/// Живые звуковые сеансы устройства: ключ программы, имя и сам сеанс.
fn sessions(d: &IMMDevice) -> Result<Vec<(String, String, IAudioSessionControl2)>> {
    unsafe {
        let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
        let all = m.GetSessionEnumerator()?;
        let mut out = vec![];
        for i in 0..all.GetCount()? {
            let Ok(c) = all.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            if c.GetState().map_or(true, |s| s == AudioSessionStateExpired) {
                continue;
            }
            if c.IsSystemSoundsSession() == S_OK {
                out.push((String::new(), "Системные звуки".into(), c));
            } else if let Some(p) = c.GetProcessId().ok().and_then(exe_of) {
                let n = friendly(&p);
                out.push((p, n, c));
            }
        }
        Ok(out)
    }
}

pub fn state() -> Result<Vec<Device>> {
    com();
    unsafe {
        let def = enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|d| device_id(&d)).unwrap_or_default();
        let mut out = vec![];
        for d in devices(eRender)? {
            let id = device_id(&d)?;
            let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else { continue };
            let peak = d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).and_then(|m| m.GetPeakValue()).unwrap_or(0.0);
            let mut apps: Vec<App> = vec![];
            for (key, name, c) in sessions(&d).unwrap_or_default() {
                let Ok(sv) = c.cast::<ISimpleAudioVolume>() else { continue };
                let volume = sv.GetMasterVolume().unwrap_or(1.0);
                let muted = sv.GetMute().is_ok_and(|b| b.as_bool());
                let peak = c.cast::<IAudioMeterInformation>().and_then(|m| m.GetPeakValue()).unwrap_or(0.0);
                // у браузера сеансов несколько: показываем одной строкой
                match apps.iter_mut().find(|a| a.key == key) {
                    Some(a) => {
                        a.volume = a.volume.max(volume);
                        a.muted &= muted;
                        a.peak = a.peak.max(peak);
                    }
                    None => apps.push(App { key, name, volume, muted, peak }),
                }
            }
            apps.sort_by_key(|a| (!a.key.is_empty(), a.name.to_lowercase()));
            out.push(Device { default: id == def, name: device_name(&d), volume: v.GetMasterVolumeLevelScalar()?, muted: v.GetMute()?.as_bool(), peak, apps, id });
        }
        out.sort_by_key(|d| !d.default);
        Ok(out)
    }
}

/// `app`: None — само устройство, иначе ключ программы.
pub fn set(device: &str, app: Option<&str>, volume: Option<f32>, muted: Option<bool>) -> Result<()> {
    com();
    let volume = volume.map(|v| v.clamp(0.0, 1.0));
    let ctx = std::ptr::null();
    unsafe {
        let d = enumerator()?.GetDevice(&HSTRING::from(device))?;
        let Some(app) = app else {
            let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
            if let Some(x) = volume {
                v.SetMasterVolumeLevelScalar(x, ctx)?;
            }
            if let Some(m) = muted {
                v.SetMute(m, ctx)?;
            }
            return Ok(());
        };
        for (key, _, c) in sessions(&d)? {
            if key != app {
                continue;
            }
            let v: ISimpleAudioVolume = c.cast()?;
            if let Some(x) = volume {
                v.SetMasterVolume(x, ctx)?;
            }
            if let Some(m) = muted {
                v.SetMute(m, ctx)?;
            }
        }
        Ok(())
    }
}

/// Делает устройство основным. Открытого способа в Windows нет: это тот же внутренний
/// интерфейс IPolicyConfig, которым пользуются все переключатели звука.
pub fn set_default(device: &str) -> Result<()> {
    const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    const SET_DEFAULT_ENDPOINT: usize = 13;
    com();
    unsafe {
        let unk: windows::core::IUnknown = CoCreateInstance(&CLIENT, None, CLSCTX_ALL)?;
        let mut p = std::ptr::null_mut::<c_void>();
        unk.query(&IID, &mut p).ok()?;
        let obj = windows::core::IUnknown::from_raw(p); // освободит ссылку при выходе
        let vtbl = *(obj.as_raw() as *const *const usize);
        let f: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT = std::mem::transmute(*vtbl.add(SET_DEFAULT_ENDPOINT));
        let id = HSTRING::from(device);
        for role in [eConsole, eMultimedia, eCommunications] {
            f(obj.as_raw(), PCWSTR(id.as_ptr()), role).ok()?;
        }
        Ok(())
    }
}

/// Значок программы как data:image/png.
pub fn icon(path: &str) -> Option<String> {
    // Оболочка Windows отдаёт значки ненадёжно, если просить из нескольких потоков или не из STA.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let path = path.to_string();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let r = load_icon(&path);
        unsafe { CoUninitialize() };
        r
    })
    .join()
    .ok()?
}

fn load_icon(path: &str) -> Option<String> {
    unsafe {
        let mut info = SHFILEINFOW::default();
        SHGetFileInfoW(&HSTRING::from(path), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if info.hIcon.is_invalid() {
            return None;
        }
        let r = icon_rgba(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        let (w, h, px) = r?;
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().ok()?.write_image_data(&px).ok()?;
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
    }
}

unsafe fn icon_rgba(icon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    let mut ii = ICONINFO::default();
    GetIconInfo(icon, &mut ii).ok()?;
    let mut bm = BITMAP::default();
    GetObjectW(ii.hbmColor.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _));
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    let mut px = vec![0u8; (w * h * 4).max(0) as usize];
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let dc = GetDC(None);
    let rows = GetDIBits(dc, ii.hbmColor, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    let _ = DeleteObject(ii.hbmColor.into());
    let _ = DeleteObject(ii.hbmMask.into());
    if rows == 0 || px.is_empty() {
        return None;
    }
    // старые значки без прозрачности
    let opaque = px.chunks_exact(4).all(|p| p[3] == 0);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        }
    }
    Some((w as u32, h as u32, px))
}

#[cfg(test)]
mod tests {
    /// Нужны настоящие звуковые устройства: cargo test -p molvi -- --ignored --nocapture
    #[test]
    #[ignore]
    fn reads_and_writes_real_devices() {
        let all = super::state().unwrap();
        assert!(all.iter().filter(|d| d.default).count() == 1);
        for d in &all {
            println!("{} {:.0} {}", d.name, d.volume * 100.0, d.muted);
            super::set(&d.id, None, Some(d.volume), Some(d.muted)).unwrap();
            for a in &d.apps {
                println!("    {} {:.0} {} значок {}", a.name, a.volume * 100.0, a.muted, super::icon(&a.key).map_or(0, |i| i.len()));
                super::set(&d.id, Some(&a.key), Some(a.volume), Some(a.muted)).unwrap();
            }
        }
        let d = all.iter().find(|d| d.default).unwrap();
        super::set_default(&d.id).unwrap(); // то же устройство: ничего не меняется
        println!("микрофоны: {:?}", crate::audio::microphones().iter().map(|m| &m.1).collect::<Vec<_>>());
        println!("снимок за {:?}", { let t = std::time::Instant::now(); super::state().unwrap(); t.elapsed() });
    }
}
