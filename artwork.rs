//! Procedural illustrations, baked into the binary so painting is just a bitmap blit.
use std::{fs, path::Path};
type Color = [f32; 3];
fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(2654435761) ^ (y as u32).wrapping_mul(2246822519);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846ca68b);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}
fn fade(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn noise(x: f32, y: f32) -> f32 {
    let i = x.floor() as i32;
    let j = y.floor() as i32;
    let a = fade(x - x.floor());
    let b = fade(y - y.floor());
    let row = |j| hash(i, j) * (1. - a) + hash(i + 1, j) * a;
    row(j) * (1. - b) + row(j + 1) * b
}
fn hill(x: f32, z: f32) -> f32 {
    noise(x * 8., z) * 0.09
        + noise(x * 25., z) * 0.046
        + noise(x * 61., z) * 0.02
        + noise(x * 147., z) * 0.009
        + noise(x * 330., z) * 0.006
}
fn lake(x: f32, y: f32) -> Color {
    let dx = x - 0.725;
    let sun = (dx * 2.42).hypot(y - 0.305);
    let horizon = 0.667;
    let water = y > horizon;
    let ripples = noise(x * 44., y * 178.);
    let y2 = if water {
        2. * horizon - y + 0.044 * (ripples - 0.5)
    } else {
        y
    };
    let mut c = mix([156., 196., 196.], [254., 233., 199.], fade(y2 * 1.72));
    c = mix(c, [255., 221., 174.], (-sun * 3.6).exp());
    let vapor = noise(x * 7., y * 21.) * 0.6
        + noise(x * 18., y * 48.) * 0.32
        + noise(x * 59., y * 134.) * 0.08;
    c = mix(c, [254., 250., 227.], 0.45 * fade((vapor - 0.23) * 1.7));
    c = mix(c, [255., 253., 221.], fade((0.084 - sun) * 440.));
    for (k, (base, slope, offset, col)) in [
        (0.51, 0.44, 0.68, [178., 195., 181.]),
        (0.635, 0.94, 0.54, [117., 166., 163.]),
        (0.676, 1.1, 0.615, [82., 141., 138.]),
        (0.75, 1.27, 0.62, [44., 114., 111.]),
        (0.78, 1.86, 0.695, [26., 84., 84.]),
    ]
    .into_iter()
    .enumerate()
    {
        let s = k as f32;
        let height = base - (x - offset).abs() * slope - hill(x, 14. + s);
        if y2 > height {
            let mist = fade((y2 - height) * 4.) * 0.66 + vapor * 0.17;
            c = mix(col, [228., 238., 218.], mist);
        }
    }
    if water {
        c = mix(c, [145., 191., 184.], 0.47 + (0.5 - ripples) * 0.08);
        c = mix(
            c,
            [238., 233., 199.],
            0.62 * (1. - fade((y - horizon) * 4.)),
        );
        let glow = (-dx.abs() * 14.).exp();
        c = mix(c, [255., 227., 185.], glow * 0.72);
        c = mix(
            c,
            [255., 251., 216.],
            fade((ripples - 0.52) * 4.) * fade((glow - 0.11) * 1.3),
        );
    }
    // Pine-covered promontory and its reflection.
    let bank = 0.82;
    let v = if y > bank {
        2. * bank - y + (ripples - 0.5) * 0.071
    } else {
        y
    };
    let ridge = 0.9 - (x - 0.785) * 1.22 - hill(x, 42.);
    let mut inside = v > ridge;
    if x > 0.76 && v > ridge - 0.26 {
        for t in 0..2 {
            let f = 38. + t as f32 * 64.;
            let center = (x * f).floor() as i32;
            for j in center - 1..=center + 1 {
                let u = (j as f32 + 0.18 + hash(j, t + 52) * 0.64) / f;
                let feet = 0.9 - (u - 0.785) * 1.22 - hill(u, 42.) + 0.023;
                let h = (0.04 + hash(j, t + 91).powi(2) * 0.197) * fade((u - 0.76) * 6.)
                    / (1. + t as f32 * 1.3);
                let a = (feet - v) / h.max(0.0001);
                let spread =
                    (1. - a) * (0.61 + 0.23 * (a * 63.).sin() + 0.5 * hash(j, (y * 610.) as i32));
                if (0.0..1.0).contains(&a) && (x - u).abs() < h * 0.073 * spread + 0.0005 {
                    inside = true;
                }
            }
        }
    }
    if inside && x > 0.765 {
        let ink = mix(
            [21., 70., 70.],
            [52., 112., 103.],
            0.54 * vapor + 0.38 * noise(x * 122., y * 29.),
        );
        c = mix(c, ink, if y > bank { 0.38 * ripples + 0.25 } else { 1. });
    }
    mix(
        c,
        [223., 237., 228.],
        0.989 * (1. - fade((x - 0.18) * 2.24)),
    )
}
fn specimen(x: f32, y: f32, kind: usize) -> Color {
    let sky = [[164., 199., 205.], [192., 209., 230.], [238., 198., 150.]][kind];
    let shade = [[28., 76., 84.], [85., 114., 154.], [75., 120., 96.]][kind];
    let u = x + y * 0.18;
    let field = noise(u * 3. + kind as f32, y * 1.32);
    let mut c = mix(sky, shade, fade(field + 0.35 * y - 0.25 * x));
    c = mix(
        c,
        [255., 249., 218.],
        0.52 * fade((x - 0.37) * 1.47 - y * 0.54),
    );
    if kind == 0 {
        for (pitch, seed) in [(6., 153), (14., 22), (34., 42)] {
            let (a, b) = (x * pitch, y * pitch / 2.54);
            let (i, j) = (a.floor() as i32, b.floor() as i32 + seed);
            let r = 0.048 + 0.17 * hash(i, j).powi(3);
            let dx = (a.fract() - 0.23 - hash(i + 5, j) * 0.54) / r;
            let dy = (b.fract() - 0.23 - hash(i, j + 7) * 0.54) / r * 0.86;
            let d = dx.hypot(dy);
            if d < 1.4 {
                c = mix(
                    c,
                    [10., 47., 61.],
                    0.43 * fade(1. - (d - 0.85).abs() * 2.3) * fade(0.75 - dy),
                );
                c = mix(
                    c,
                    [243., 254., 255.],
                    0.87 * fade(1. - (d - 0.75).abs() * 2.7) * fade(dy + 0.1),
                );
                c = mix(c, [255.; 3], fade(1. - (dx + 0.27).hypot(dy + 0.48) * 1.87));
            }
        }
    } else if kind == 1 {
        let p = x * 2.54;
        for t in [0.35f32, 1.39, 2.44] {
            let a = p * t.cos() - y * t.sin();
            let b = p * t.sin() + y * t.cos();
            let k = noise(a * 6., b * 72.) * noise(a * 4., b * 9.);
            c = mix(c, [240., 250., 255.], 0.75 * fade((k - 0.19) * 2.));
        }
    } else {
        for j in 0..22 {
            let d = ((x - hash(j, 19)) * 2.54).hypot(y - hash(j, 10));
            let r = 0.08 + 0.24 * hash(j, 78);
            c = mix(
                c,
                [255., 250., 218.],
                (0.1 + 0.41 * hash(j, 21)) * fade((r - d) / (r * 0.85)),
            );
        }
    }
    c
}
pub fn paint(dir: &Path) {
    for (kind, (w, h, r, file)) in [
        (1172, 484, 38, "lake"),
        (368, 144, 22, "rain"),
        (368, 144, 22, "snow"),
        (368, 144, 22, "light"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                let col = if kind == 0 {
                    lake(u, v)
                } else {
                    specimen(u, v, kind - 1)
                };
                let dx = (r - x.min(w - 1 - x)).max(0) as f32;
                let dy = (r - y.min(h - 1 - y)).max(0) as f32;
                let a = (r as f32 + 0.5 - dx.hypot(dy)).clamp(0., 1.);
                let grain = (hash(x, y) - 0.5) * [13., 17., 25., 9.][kind];
                for v in col.into_iter().rev() {
                    pixels.push(((v + grain).clamp(0., 255.) * a) as u8);
                }
                pixels.push((a * 255.) as u8);
            }
        }
        fs::write(dir.join(file), pixels).unwrap();
    }
}
