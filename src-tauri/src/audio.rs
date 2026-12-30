//! Список микрофонов и запись через WASAPI. Windows сама приводит звук к 16 кГц моно.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::{Result, HSTRING};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// COM для текущего потока. Повторный вызов безвреден.
pub fn com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub fn device_id(d: &IMMDevice) -> Result<String> {
    unsafe {
        let p = d.GetId()?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        Ok(s)
    }
}

pub fn device_name(d: &IMMDevice) -> String {
    unsafe { d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName)) }
        .map(|v| v.to_string())
        .unwrap_or_default()
}

pub fn devices(flow: EDataFlow) -> Result<Vec<IMMDevice>> {
    unsafe {
        let all = enumerator()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        (0..all.GetCount()?).map(|i| all.Item(i)).collect()
    }
}

pub fn microphones() -> Vec<(String, String)> {
    com();
    devices(eCapture).unwrap_or_default().iter().filter_map(|d| Some((device_id(d).ok()?, device_name(d)))).collect()
}

/// Пишет, пока не поднят `stop`. `sink` получает куски звука 16 кГц.
pub fn capture(mic: Option<&str>, stop: &AtomicBool, mut sink: impl FnMut(&[f32])) -> Result<()> {
    com();
    unsafe {
        let en = enumerator()?;
        let chosen = mic.and_then(|id| en.GetDevice(&HSTRING::from(id)).ok()).filter(|d| d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE));
        let dev = match chosen {
            Some(d) => d,
            None => en.GetDefaultAudioEndpoint(eCapture, eConsole)?,
        };
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let fmt = WAVEFORMATEX {
            wFormatTag: 3, // IEEE float
            nChannels: 1,
            nSamplesPerSec: 16_000,
            nAvgBytesPerSec: 64_000,
            nBlockAlign: 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &fmt, None)?;
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        loop {
            // флаг читаем до выборки, чтобы забрать и хвост последнего слова
            let last = stop.load(Relaxed);
            while cap.GetNextPacketSize()? > 0 {
                let (mut data, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                cap.GetBuffer(&mut data, &mut n, &mut fl, None, None)?;
                if fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    sink(&vec![0.0; n as usize]);
                } else if n > 0 {
                    sink(std::slice::from_raw_parts(data as *const f32, n as usize));
                }
                cap.ReleaseBuffer(n)?;
            }
            if last {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        client.Stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Секунда с каждого микрофона; звук не сохраняется, считается только громкость.
    #[test]
    #[ignore]
    fn records_from_every_microphone() {
        for (id, name) in microphones() {
            let stop = AtomicBool::new(false);
            let (mut n, mut peak, t) = (0, 0.0f32, std::time::Instant::now());
            let mut first = None;
            capture(Some(&id), &stop, |x| {
                first.get_or_insert(t.elapsed());
                n += x.len();
                peak = x.iter().fold(peak, |p, v| p.max(v.abs()));
                if n >= 16_000 {
                    stop.store(true, Relaxed);
                }
            })
            .unwrap();
            println!("{name}: {n} отсчётов за {:?}, первый звук через {first:?}, пик {peak:.4}", t.elapsed());
            assert!((0.7..1.6).contains(&t.elapsed().as_secs_f32()));
        }
    }
}
