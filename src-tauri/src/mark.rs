//! Знак приложения: пять полосок голоса, которые складываются в букву М. Рисуется и в трее.
use tauri::image::Image;

const N: usize = 32;
/// Верх и низ каждой полоски в покое, доли высоты.
const REST: [(f32, f32); 5] = [(0.12, 0.88), (0.24, 0.60), (0.40, 0.76), (0.24, 0.60), (0.12, 0.88)];

fn draw(bars: [(f32, f32); 5], light: bool) -> Image<'static> {
    let c = if light { 0 } else { 255 };
    let mut px = vec![0u8; N * N * 4];
    let (w, step) = (4.0f32, 6.5f32);
    let x0 = (N as f32 - (step * 4.0 + w)) / 2.0;
    for (i, (top, bot)) in bars.into_iter().enumerate() {
        let cx = x0 + step * i as f32 + w / 2.0;
        let (a, b) = (top * N as f32 + w / 2.0, (bot * N as f32 - w / 2.0).max(top * N as f32 + w / 2.0));
        for y in 0..N {
            for x in 0..N {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = ((fx - cx).powi(2) + (fy - fy.clamp(a, b)).powi(2)).sqrt() - w / 2.0;
                let alpha = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
                let p = &mut px[(y * N + x) * 4..][..4];
                if alpha > p[3] {
                    p.copy_from_slice(&[c, c, c, alpha]);
                }
            }
        }
    }
    Image::new_owned(px, N as u32, N as u32)
}

pub fn idle(light: bool) -> Image<'static> {
    draw(REST, light)
}

/// Слушаем: полоски ходят от голоса, в тишине чуть дышат.
pub fn listening(level: f32, t: f32, light: bool) -> Image<'static> {
    let mut b = REST;
    for (i, r) in b.iter_mut().enumerate() {
        let wave = 0.5 + 0.5 * (t * 9.0 + i as f32 * 1.7).sin();
        let h = 0.09 + (0.07 + 0.34 * level) * (0.35 + 0.65 * wave);
        *r = (0.5 - h, 0.5 + h);
    }
    draw(b, light)
}

/// Думаем: по полоскам пробегает волна.
pub fn thinking(t: f32, light: bool) -> Image<'static> {
    let mut b = REST;
    for (i, r) in b.iter_mut().enumerate() {
        let h = 0.08 + 0.16 * (t * 8.0 - i as f32 * 0.8).sin().max(0.0);
        *r = (0.5 - h, 0.5 + h);
    }
    draw(b, light)
}
