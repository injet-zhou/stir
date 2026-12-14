use std::{cell::RefCell, collections::HashMap};
use windows::{
    core::*,
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC,
        },
    },
};
use windows_numerics::Vector2;

pub struct Canvas {
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    write: IDWriteFactory,
    fonts: RefCell<HashMap<(u32, u32, bool), IDWriteTextFormat>>,
    images: RefCell<HashMap<usize, ID2D1Bitmap>>,
}

fn color(rgb: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (rgb >> 16) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a: 1.,
    }
}
pub type Rect = [f32; 4];
fn rect([x, y, w, h]: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn rounded(bounds: Rect, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(bounds),
        radiusX: r,
        radiusY: r,
    }
}
fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
const FORMAT: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};
impl Canvas {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                    ..FORMAT
                },
                ..Default::default()
            })?;
            let brush = target.CreateSolidColorBrush(&color(0), None)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                target,
                brush,
                write,
                fonts: RefCell::default(),
                images: RefCell::default(),
            })
        }
    }
    pub unsafe fn begin(&self, hdc: HDC, bounds: RECT, dpi: f32, bg: u32) -> Result<()> {
        self.target.BindDC(hdc, &bounds)?;
        self.target.SetDpi(dpi, dpi);
        self.target.BeginDraw();
        self.target.Clear(Some(&color(bg)));
        Ok(())
    }
    pub fn end(&self) -> Result<()> {
        unsafe { self.target.EndDraw(None, None) }
    }
    fn ink(&self, rgb: u32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&color(rgb));
        }
        &self.brush
    }
    pub fn fill(&self, b: Rect, r: f32, c: u32) {
        unsafe {
            self.target
                .FillRoundedRectangle(&rounded(b, r), self.ink(c))
        }
    }
    pub fn outline(&self, b: Rect, r: f32, c: u32, w: f32) {
        unsafe {
            self.target
                .DrawRoundedRectangle(&rounded(b, r), self.ink(c), w, None)
        }
    }
    pub fn line(&self, [x, y, u, v]: Rect, c: u32, w: f32) {
        unsafe {
            self.target
                .DrawLine(point(x, y), point(u, v), self.ink(c), w, None)
        }
    }
    pub fn circle(&self, x: f32, y: f32, r: f32, c: u32, w: f32) {
        let e = D2D1_ELLIPSE {
            point: point(x, y),
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            if w == 0. {
                self.target.FillEllipse(&e, self.ink(c))
            } else {
                self.target.DrawEllipse(&e, self.ink(c), w, None)
            }
        }
    }
    pub fn label(&self, text: &str, b: Rect, pt: u32, weight: u32, c: u32, center: bool) {
        unsafe {
            let mut cache = self.fonts.borrow_mut();
            let font = cache.entry((pt, weight, center)).or_insert_with(|| {
                let family = if weight == 1 {
                    w!("Segoe Fluent Icons")
                } else if pt >= 22 {
                    w!("Segoe UI Variable Display")
                } else {
                    w!("Microsoft YaHei UI")
                };
                let f = self
                    .write
                    .CreateTextFormat(
                        family,
                        None,
                        DWRITE_FONT_WEIGHT(if weight == 1 { 400 } else { weight as i32 }),
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        pt as f32,
                        w!("zh-CN"),
                    )
                    .unwrap();
                let _ = f.SetTextAlignment(if center {
                    DWRITE_TEXT_ALIGNMENT_CENTER
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                });
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                f
            });
            self.target.DrawText(
                &text.encode_utf16().collect::<Vec<_>>(),
                &*font,
                &rect(b),
                self.ink(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    pub fn icon(&self, text: &str, x: f32, y: f32, size: u32, c: u32) {
        self.label(text, [x - 15., y - 15., 30., 30.], size, 1, c, true)
    }
    pub fn image(&self, id: usize, x: f32, y: f32) {
        let (w, h) = if id == 0 { (1172, 484) } else { (368, 144) };
        let b = rect([x, y, w as f32 / 2., h as f32 / 2.]);
        unsafe {
            let mut cache = self.images.borrow_mut();
            let bmp = cache.entry(id).or_insert_with(|| {
                let src: &[u8] = match id {
                    0 => include_bytes!(concat!(env!("OUT_DIR"), "/lake")),
                    1 => include_bytes!(concat!(env!("OUT_DIR"), "/rain")),
                    2 => include_bytes!(concat!(env!("OUT_DIR"), "/snow")),
                    _ => include_bytes!(concat!(env!("OUT_DIR"), "/light")),
                };
                self.target
                    .CreateBitmap(
                        D2D_SIZE_U {
                            width: w,
                            height: h,
                        },
                        Some(src.as_ptr().cast()),
                        w * 4,
                        &D2D1_BITMAP_PROPERTIES {
                            pixelFormat: FORMAT,
                            dpiX: 96.,
                            dpiY: 96.,
                        },
                    )
                    .unwrap()
            });
            self.target.DrawBitmap(
                &*bmp,
                Some(&b),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }
}
