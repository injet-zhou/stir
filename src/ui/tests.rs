use super::*;
use windows::Win32::{Foundation::RECT, Graphics::Gdi::*};

#[test]
fn reading_keeps_the_home_countdown_and_history_in_sync() {
    let mut data = Data::default();
    let mut engine = Engine::default();
    let r = data.settings.rhythm();
    for second in 0..=585 {
        let idle = if (521..=565).contains(&second) {
            (second - 520) * 1000
        } else {
            0
        };
        let now = second * 1000;
        let change = engine.tick(
            r,
            stir_core::Sample {
                now,
                idle,
                ..Default::default()
            },
        );
        data.record(1, change);
        if second == 210 || second == 585 {
            let (label, ms) = countdown(&engine, &data, now);
            assert_eq!(label, "距离微休息");
            assert_eq!(duration(ms), if second == 210 { "16:30" } else { "10:15" });
        }
    }
    let day = data.day(1);
    assert_eq!((day.active, day.micro, day.rest), (585_000, 0, 0));
}

// Developer-only, off-screen screenshot of our own controls, without starting a tray instance.
#[test]
#[ignore]
fn paint_pages() {
    unsafe {
        let c = Canvas::new().unwrap();
        let mut ui = Ui::default();
        let data = Data::default();
        let mut engine = Engine::default();
        let r = data.settings.rhythm();
        engine.tick(r, stir_core::Sample::default());
        let mut pixels = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let (width, height) = (WIDTH as i32, HEIGHT as i32);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: 40,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let bm = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0).unwrap();
        let old = SelectObject(dc, bm.into());
        for page in 0..5 {
            ui.page = if page < 3 { page } else { 0 };
            let quiet = (page == 4).then_some(Quiet::Busy);
            let now = if page >= 3 { r.rest + 245_000 } else { 0 };
            engine.tick(
                r,
                stir_core::Sample {
                    now,
                    quiet: quiet.is_some(),
                    ..Default::default()
                },
            );
            let m = Model {
                engine: &engine,
                data: &data,
                now,
                preview: false,
                quiet,
                notice: "",
            };
            c.begin(
                dc,
                RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
                96.,
                BG,
            )
            .unwrap();
            ui.draw(&c, &m);
            c.end().unwrap();
            let mut bmp = b"BM".to_vec();
            let bytes = width * height * 4;
            for field in [
                bytes + 54,
                0,
                54,
                40,
                width,
                -height,
                0x200001,
                0,
                bytes,
                0,
                0,
                0,
                0,
            ] {
                bmp.extend(field.to_le_bytes())
            }
            bmp.extend(std::slice::from_raw_parts(
                pixels.cast::<u8>(),
                bytes as usize,
            ));
            std::fs::write(format!("target/page-{page}.bmp"), bmp).unwrap();
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bm.into());
        let _ = DeleteDC(dc);
    }
}
