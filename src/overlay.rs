//! One non-interactive composition target, a passive strip and a small,
//! deliberately armed input surface. All coordinates except window placement
//! and cursor sampling are in device-independent pixels.
use crate::{
    data::{self, Data},
    fog::{Fog, Screen},
};
use stir_core::{Engine, Wipe, BAR};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    UI::Composition::Compositor,
};

const PREVIEW: u64 = 20_000;
#[derive(Default)]
pub struct Overlay {
    pub glass: HWND,
    pub strip: HWND,
    pub grip: HWND,
    pub screen: Screen,
    pub preview: Option<u64>,
    pub notice: &'static str,
    pub progress: f32,
    pub confirmed: Option<u64>,
    pub fog: Option<Fog>,
    comp: Option<Compositor>,
    stroke: Option<Wipe>,
    hover: Option<(u64, POINT)>,
    grip_center: Option<(f32, f32)>,
    last_draw: u64,
    born: u64,
    retry: u64,
    fade: Option<(u64, f32)>,
    last_strength: f32,
    last_style: u8,
    bar_visible: bool,
}
pub unsafe fn hide(win: HWND) {
    if IsWindowVisible(win).as_bool() {
        let _ = ShowWindow(win, SW_HIDE);
    }
}
unsafe fn show(win: HWND, x: i32, y: i32, w: i32, h: i32) {
    let _ = SetWindowPos(
        win,
        Some(HWND_TOPMOST),
        x,
        y,
        w,
        h,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}
pub unsafe fn round(win: HWND, w: i32, h: i32, r: i32) {
    let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r);
    if SetWindowRgn(win, Some(region), true) == 0 {
        let _ = DeleteObject(region.into());
    }
}
unsafe fn alpha(win: HWND, a: f32) {
    let _ = SetLayeredWindowAttributes(win, COLORREF(0), (a.clamp(0., 1.) * 255.) as u8, LWA_ALPHA);
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn fade(age: u64, length: u64, ramp: f32) -> f32 {
    ease(age.min(length.saturating_sub(age)) as f32 / ramp)
}

impl Overlay {
    pub unsafe fn reset(&mut self) {
        hide(self.glass);
        hide(self.grip);
        hide(self.strip);
        self.bar_visible = false;
        self.grip_center = None;
        self.stroke = None;
        self.hover = None;
        self.fog = None;
        self.fade = None;
        self.last_draw = 0;
        self.last_strength = 0.;
    }

    pub unsafe fn start(&mut self) -> Result<()> {
        if self.comp.is_none() {
            self.comp = Some(Compositor::new()?);
        }
        let fog = Fog::new(self.glass, self.comp.as_ref().unwrap(), self.screen)?;
        self.notice = if fog.software {
            "当前使用软件渲染，已降低分辨率与刷新频率。"
        } else if !fog.blur {
            "此设备未启用系统背景模糊，当前仅显示雾面纹理。"
        } else {
            ""
        };
        self.fog = Some(fog);
        Ok(())
    }

    pub unsafe fn sample_cursor(&self) -> Option<(POINT, f32, f32)> {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        let s = self.screen;
        Some((
            p,
            (p.x - s.x) as f32 / s.scale,
            (p.y - s.y) as f32 / s.scale,
        ))
    }

    pub unsafe fn press(&mut self, now: u64) {
        if self.grip_center.is_none() {
            return;
        }
        if let Some((_, x, y)) = self.sample_cursor() {
            self.stroke = Some(Wipe::new(now, (x, y)));
            self.progress = 0.;
            if let Some(f) = self.fog.as_mut() {
                f.trail.push([x, y], now, true);
            }
        }
    }

    unsafe fn pointer(&mut self, now: u64) -> bool {
        let Some((pt, x, y)) = self.sample_cursor() else {
            return false;
        };
        let s = self.screen;
        let w = s.width as f32 / s.scale;
        let h = s.height as f32 / s.scale;
        let held = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0;
        let mut success = false;
        if let Some(stroke) = &mut self.stroke {
            if held
                && (0.0..w).contains(&x)
                && (0.0..h).contains(&y)
                && x.min(w - x) < (w * 0.18).max(112.)
            {
                self.progress = stroke.step(now, (x, y));
                if let Some(f) = &mut self.fog {
                    f.trail.push([x, y], now, false);
                }
                let _ = InvalidateRect(Some(self.grip), None, false);
                if self.progress < 1. {
                    return false;
                }
                success = true;
            }
            self.stroke = None;
        }
        if let Some((a, b)) = self.grip_center {
            if !success && !held && (a - x).abs() < 34. && (b - y).abs() < 44. {
                return false;
            }
            hide(self.grip);
            self.grip_center = None;
            self.hover = None;
            self.progress = 0.;
        }
        if !held && x.min(w - x) >= 0. && x.min(w - x) < 26. && y > 80. && y < h - 80. {
            let (start, last) = self.hover.get_or_insert((now, pt));
            if ((pt.x - last.x) as f32).hypot((pt.y - last.y) as f32) > 12. * s.scale {
                *last = pt;
                *start = now;
            }
            if now - *start >= 520 {
                let cx = if x < w / 2. { 22. } else { w - 22. };
                self.grip_center = Some((cx, y));
                let px = |v: f32| (v * s.scale).round() as i32;
                round(self.grip, px(44.), px(60.), px(40.));
                alpha(self.grip, 0.93);
                show(
                    self.grip,
                    s.x + px(cx - 22.),
                    s.y + px(y - 30.),
                    px(44.),
                    px(60.),
                );
                let _ = InvalidateRect(Some(self.grip), None, false);
            }
        } else {
            self.hover = None;
        }
        success
    }

    unsafe fn bar(&mut self, now: u64, engine: &Engine) -> bool {
        let status = self
            .confirmed
            .map(|at| (now - at, 3400))
            .filter(|(age, len)| age < len);
        if status.is_none() {
            self.confirmed = None;
        }
        let Some((age, len)) = status.or_else(|| engine.bar_age(now).map(|v| (v, BAR))) else {
            if self.bar_visible {
                hide(self.strip);
                self.bar_visible = false;
            }
            return false;
        };
        let visible = fade(age, len, 520.);
        let s = self.screen;
        if !self.bar_visible || visible < 1. || age < 600 {
            let px = |v: f32| (v * s.scale).round() as i32;
            let (w, h) = (px(322.), px(52.));
            if !self.bar_visible {
                round(self.strip, w, h, h);
            }
            alpha(self.strip, visible * 0.96);
            show(
                self.strip,
                s.x + (s.width - w) / 2,
                s.y + s.height - px(122. + visible * 9.),
                w,
                h,
            );
            if !self.bar_visible {
                let _ = InvalidateRect(Some(self.strip), None, false);
            }
            self.bar_visible = true;
        }
        visible < 1.
    }

    /// Returns the next requested wake interval. A passive visible surface
    /// samples the pointer independently of the much slower shader schedule.
    pub unsafe fn update(&mut self, now: u64, e: &mut Engine, d: &mut Data) -> u32 {
        if e.quiet || self.screen.height < 1 || self.screen.width < 1 {
            self.preview = None;
            self.confirmed = None;
            self.reset();
            return 1000;
        }
        if self.preview.is_some_and(|t| now - t >= PREVIEW) {
            self.preview = None;
        }
        let preview = self.preview.is_some();
        let mut strength = self
            .preview
            .map(|t| fade(now - t, PREVIEW, 1350.) * 0.92)
            .unwrap_or_else(|| e.fog(now));
        if !preview
            && e.due.is_none()
            && self.fog.is_some()
            && self.fade.is_none()
            && self.last_strength > 0.01
        {
            self.fade = Some((now, self.last_strength));
            hide(self.grip);
            self.stroke = None;
            self.grip_center = None;
        }
        if let Some((start, from)) = self.fade {
            let t = (now - start) as f32 / 2300.;
            strength = from * (1. - ease(t));
            if t >= 1. {
                self.fade = None;
            }
        }
        let mut fast = self.bar(now, e);
        if strength <= 0. && !preview {
            if self.fog.is_some() {
                hide(self.glass);
                hide(self.grip);
                self.fog = None;
                self.hover = None;
                self.grip_center = None;
                self.stroke = None;
            }
            return if fast {
                16
            } else if self.bar_visible {
                80
            } else {
                1000
            };
        }
        if now < self.retry {
            return 1000;
        }
        if self.fog.is_none() {
            if self.start().is_err() {
                self.notice = "雾层初始化失败，稍后自动重试。";
                self.retry = now + 15_000;
                return 1000;
            }
            self.born = now;
            self.last_draw = 0;
        }
        if self.fade.is_none() && self.pointer(now) {
            if !preview && e.postpone(now) {
                d.day(data::today().0).wipes += 1;
                d.save();
                self.confirmed = Some(now);
                self.bar_visible = false;
            }
            self.preview = None;
            self.fade = Some((now, self.last_strength));
        }
        self.last_strength = strength;
        let age = now - self.born;
        let t = (age % 2_900_000) as f32 / 1000.;
        let fog = self.fog.as_mut().unwrap();
        let dragging = self.stroke.is_some();
        let falling = d.settings.style == 0 && t % 29. < 2.5;
        let anim = self.fade.is_some()
            || (preview && (age < 1800 || self.preview.is_some_and(|v| now - v > 18_500)));
        let frame = if fog.software {
            if dragging || anim {
                80
            } else {
                1000
            }
        } else if dragging || anim {
            16
        } else if falling {
            40
        } else {
            500
        };
        // GetTickCount64 can advance by 15 ms on a nominal 16 ms timer.
        // Allow its quantization error during animation without busy waiting.
        if now - self.last_draw + 1 >= frame
            || self.last_draw == 0
            || self.last_style != d.settings.style
        {
            if fog.draw(now, t, strength, d.settings.style).is_err() {
                self.reset();
                self.notice = "图形设备发生变化，正在重新连接。";
                self.retry = now + 2000;
                return 1000;
            }
            if self.last_draw == 0 {
                let s = self.screen;
                show(self.glass, s.x, s.y, s.width, s.height);
            }
            self.last_draw = now;
            self.last_style = d.settings.style;
        }
        fast |= dragging;
        if fast {
            16
        } else {
            frame.min(80) as u32
        }
    }
}
