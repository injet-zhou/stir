use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
mod artwork;

fn sdk() -> PathBuf {
    if let Some(dir) = env::var_os("STIR_SDK_BIN") {
        return dir.into();
    }
    let root = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10/bin");
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|v| v.path().join(arch))
        .filter(|p| p.join("fxc.exe").exists() && p.join("rc.exe").exists())
        .max()
        .expect("Install Windows 10/11 SDK or set STIR_SDK_BIN to its x64 bin directory")
}

// Generate a multi-size application icon from the same three waves as the UI.
fn icon(path: &Path) {
    let sizes = [16u32, 20, 24, 32, 48, 64, 128];
    let mut data = vec![0u8; 6 + 16 * sizes.len()];
    data[2] = 1;
    data[4] = sizes.len() as u8;
    for (i, w) in sizes.into_iter().enumerate() {
        let entry = 6 + i * 16;
        let len = 40 + w * w * 4 + w * w.div_ceil(32) * 4;
        let start = data.len() as u32;
        data[entry..entry + 8].copy_from_slice(&[w as u8, w as u8, 0, 0, 1, 0, 32, 0]);
        data[entry + 8..entry + 12].copy_from_slice(&len.to_le_bytes());
        data[entry + 12..entry + 16].copy_from_slice(&start.to_le_bytes());
        for v in [40, w, 2 * w, 0x200001, 0, w * w * 4, 0, 0, 0, 0] {
            data.extend(v.to_le_bytes());
        }
        for y in (0..w).rev() {
            for x in 0..w {
                let mut count = 0;
                let mut ink = 0;
                for a in 0..16 {
                    let u = (x as f32 + ((a % 4) as f32 + 0.5) / 4.) / w as f32 - 0.5;
                    let v = (y as f32 + ((a / 4) as f32 + 0.5) / 4.) / w as f32 - 0.5;
                    if u.powi(4) + v.powi(4) > 0.49f32.powi(4) {
                        continue;
                    }
                    count += 1;
                    if (-1..=1).any(|j| {
                        let t = (u + j as f32 * 0.024).clamp(-0.286, 0.286);
                        let d = v - j as f32 * 0.165 + (t * 10.).sin() * 0.051;
                        (u + j as f32 * 0.024 - t).hypot(d) < 0.046
                    }) {
                        ink += 1
                    }
                }
                for c in [96, 103, 33] {
                    data.push((c + (249 - c) * ink / 16) as u8);
                }
                data.push((count * 255 / 16) as u8);
            }
        }
        data.resize((start + len) as usize, 0);
    }
    fs::write(path, data).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=src/fog.hlsl");
    println!("cargo:rerun-if-changed=artwork.rs");
    println!("cargo:rerun-if-env-changed=STIR_SDK_BIN");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let dir = sdk();
    for stage in ["vs", "ps"] {
        assert!(Command::new(dir.join("fxc.exe"))
            .args([
                "/nologo",
                "/WX",
                "/O3",
                "/T",
                &format!("{stage}_5_0"),
                "/E",
                stage,
                "/Fo"
            ])
            .arg(out.join(format!("{stage}.cso")))
            .arg("src/fog.hlsl")
            .status()
            .unwrap()
            .success());
    }
    icon(&out.join("stir.ico"));
    artwork::paint(&out);
    fs::write(out.join("app.rc"), "1 ICON \"stir.ico\"\n").unwrap();
    assert!(Command::new(dir.join("rc.exe"))
        .current_dir(&out)
        .args(["/nologo", "app.rc"])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-arg={}", out.join("app.res").display());
}
