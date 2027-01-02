//! Фразы из одного слова: cargo run --release -p engine --example one -- файл.wav ...
//! Каждое слово с разной тишиной вокруг: программа слышит его ровно так же после отпускания клавиш.
fn main() {
    let e = engine::Engine::load("models".as_ref(), "packs".as_ref()).unwrap();
    let mut r = 7u32;
    let mut rnd = || { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 16) as f32 / 32768.0 - 1.0 };
    let (mut wrong, mut heard) = (vec![], 0);
    for i in 0..60 {
        // по 2 с: щелчки клавиш, шум, гул, пищалка разной громкости
        let amp = [0.02, 0.1, 0.4][i % 3];
        let x: Vec<f32> = (0..32000).map(|n| {
            let t = n as f32 / 16000.0;
            let since = (t * (1.0 + (i % 5) as f32)).fract() / (1.0 + (i % 5) as f32);
            amp * match i / 15 {
                0 => rnd() * (-since * 150.0).exp(),
                1 => rnd() * 0.5,
                2 => (t * 6.283 * (50.0 + i as f32 * 7.0)).sin() * (-since * 12.0).exp(),
                _ => (t * 6.283 * (200.0 * (i - 40) as f32)).sin() * if since < 0.15 { 1.0 } else { 0.0 },
            } + rnd() * 0.001
        }).collect();
        if let Some(h) = e.hear(&x, "ru") {
            heard += 1;
            let t = e.transcribe(&x, &h.lang).unwrap();
            if !t.is_empty() { wrong.push((i, t)); }
        }
    }
    println!("не речь: 60 записей, приняты за речь {heard}, выдуман текст {wrong:?}");
    for f in std::env::args().skip(1) {
        let b = std::fs::read(&f).unwrap();
        let a: Vec<f32> = b[46..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        let loud = |x: &&f32| x.abs() > 0.01;
        let (s, n) = (a.iter().position(|x| loud(&x)).unwrap(), a.iter().rposition(|x| loud(&x)).unwrap());
        print!("{:14} {:.2}с", f.rsplit(['/', '\\']).next().unwrap(), (n - s) as f32 / 16000.0);
        for gain in [1.0, 0.1] {
            for (before, after) in [(0.1, 0.0), (0.3, 0.2), (1.0, 1.0)] {
                // тихий шум вместо мёртвой тишины, как у микрофона
                let mut r = 1u32;
                let mut noise = || { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 16) as f32 / 65536.0 * 0.002 - 0.001 };
                let mut x: Vec<f32> = (0..(before * 16000.0) as usize).map(|_| noise()).collect();
                x.extend(a[s..=n].iter().map(|v| v * gain + noise()));
                x.extend((0..(after * 16000.0) as usize).map(|_| noise()));
                let out = match e.hear(&x, "ru") {
                    None => "--".into(),
                    Some(h) => format!("{} {:.2} {:?}", h.lang, h.p, e.transcribe(&x, &h.lang).unwrap()),
                };
                print!(" | {out}");
            }
        }
        println!();
    }
}
