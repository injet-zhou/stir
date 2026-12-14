#![windows_subsystem = "windows"]
mod data;
mod fog;
mod native;
mod overlay;
mod sense;
mod ui;

use data::Data;
use native::{Shell, REOPEN, TRAY};
use overlay::{hide, Overlay};
use sense::Sense;
use std::cell::RefCell;
use stir_core::{Engine, MINUTE};
use ui::{Action, Canvas, Model, Ui};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{SystemInformation::GetTickCount64, WinRT::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

thread_local! {static APP:RefCell<Option<App>>=const {RefCell::new(None)};}
struct App {
    data: Data,
    engine: Engine,
    sense: Sense,
    shell: Shell,
    layer: Overlay,
    canvas: Option<Canvas>,
    ui: Ui,
    probe: u64,
    saved: u64,
    tip: String,
    rate: u32,
}

impl App {
    unsafe fn tick(&mut self, force: bool) {
        let now = GetTickCount64();
        let visible =
            IsWindowVisible(self.shell.win).as_bool() && !IsIconic(self.shell.win).as_bool();
        let sample = force || now - self.probe >= if self.layer.fog.is_some() { 320 } else { 990 };
        if sample {
            let (mut s, screen) = self.sense.sample(now, &self.data.settings);
            // A user-initiated preview in the foreground settings window may
            // run during QUNS_BUSY. Never override a lock, D3D or presentation.
            if self.layer.preview.is_some()
                && self.sense.quiet == Some(sense::Quiet::Busy)
                && GetForegroundWindow() == self.shell.win
            {
                s.quiet = false;
                self.sense.quiet = None;
            }
            let change = self.engine.tick(self.data.settings.rhythm(), s);
            if self.layer.screen != screen {
                self.layer.reset();
                self.layer.screen = screen;
            }
            self.probe = now;
            let completed = change.completed.is_some();
            self.data.record(data::today().0, change);
            if completed || now - self.saved >= MINUTE {
                self.data.save();
                self.saved = now;
            }
            let (label, left) = ui::countdown(&self.engine, &self.data, now);
            let tip = if self.engine.paused {
                "Stir · 已暂停".into()
            } else if let Some(reason) = self.sense.quiet {
                format!("Stir · {label} · {}", ui::quiet_label(reason))
            } else {
                format!("Stir · {label}  {} 分钟", left.div_ceil(MINUTE))
            };
            if self.tip != tip {
                self.shell.tray(NIM_MODIFY, &tip);
                self.tip = tip;
            }
        }
        let preview = self.layer.preview;
        let confirmed = self.layer.confirmed;
        let rate = self.layer.update(now, &mut self.engine, &mut self.data);
        if !visible
            && self.layer.fog.is_none()
            && self.layer.confirmed.is_none()
            && self.engine.bar_age(now).is_none()
        {
            self.canvas = None;
        }
        if visible && (sample || preview != self.layer.preview || confirmed != self.layer.confirmed)
        {
            self.shell.repaint();
        }
        if self.rate != rate {
            self.rate = rate;
            SetTimer(Some(self.shell.win), 1, rate, None);
        }
    }
    unsafe fn action(&mut self, a: Action) {
        let now = GetTickCount64();
        match a {
            Action::Page(i) => {
                self.ui.page = i;
                self.ui.hover = None;
                let _ = ShowWindow(self.shell.edit, if i == 2 { SW_SHOWNA } else { SW_HIDE });
                let _ = SetFocus(Some(self.shell.win));
            }
            Action::Hide => {
                if cfg!(feature = "demo") {
                    PostQuitMessage(0);
                    return;
                }
                hide(self.shell.win);
                self.canvas = None;
                self.ui.hover = None;
                self.ui.focus = None;
                self.data.save();
            }
            Action::Minimize => {
                let _ = ShowWindow(self.shell.win, SW_MINIMIZE);
            }
            Action::Edit => {
                let _ = SetFocus(Some(self.shell.edit));
            }
            Action::Pause => {
                self.engine.paused = !self.engine.paused;
                self.layer.preview = None;
                self.layer.confirmed = None;
                self.layer.reset();
            }
            Action::Style(i) => {
                self.data.settings.style = i;
                self.data.save();
            }
            Action::Preview => {
                self.layer.reset();
                self.layer.notice = "";
                self.layer.preview = if self.layer.preview.is_some() {
                    None
                } else {
                    Some(now)
                };
            }
            Action::Audio => {
                self.data.settings.audio = !self.data.settings.audio;
                self.data.save();
            }
            Action::Busy => {
                self.data.settings.quiet_when_busy = !self.data.settings.quiet_when_busy;
                self.data.save();
            }
            Action::Adjust(i, j) => {
                self.data.settings.adjust(i, j);
                self.data.save();
            }
        }
        self.tick(true);
        self.shell.repaint();
    }

    unsafe fn paint(&mut self, win: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(win, &mut ps);
        if win != self.layer.glass {
            let mut bounds = RECT::default();
            let _ = GetClientRect(win, &mut bounds);
            let main = win == self.shell.win;
            let dpi = if main {
                self.shell.dpi
            } else {
                self.layer.screen.scale * 96.
            };
            let bg = if main { ui::BG } else { ui::BAR_BG };
            if self.canvas.is_none() {
                self.canvas = Canvas::new().ok();
            }
            if let Some(c) = &self.canvas {
                if c.begin(dc, bounds, dpi, bg).is_ok() {
                    if main {
                        self.ui.draw(
                            c,
                            &Model {
                                engine: &self.engine,
                                data: &self.data,
                                now: GetTickCount64(),
                                preview: self.layer.preview.is_some(),
                                quiet: self.sense.quiet,
                                notice: self.layer.notice,
                            },
                        );
                    } else if win == self.layer.strip {
                        ui::strip(c, &self.engine, &self.data, self.layer.confirmed.is_some());
                    } else {
                        ui::handle(c, self.layer.progress);
                    }
                    if c.end().is_err() {
                        self.canvas = None;
                    }
                }
            }
        }
        let _ = EndPaint(win, &ps);
    }

    unsafe fn event(&mut self, win: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        if msg == WM_PAINT {
            self.paint(win);
            return Some(0);
        }
        if win != self.shell.win {
            if msg == WM_MOUSEACTIVATE {
                return Some(MA_NOACTIVATE as isize);
            }
            if win == self.layer.grip {
                if msg == WM_LBUTTONDOWN {
                    self.layer.press(GetTickCount64());
                    self.tick(false);
                    return Some(0);
                }
                if msg == WM_SETCURSOR {
                    let _ = SetCursor(LoadCursorW(None, IDC_HAND).ok());
                    return Some(1);
                }
            }
            return None;
        }
        let k = self.shell.dpi / 96.;
        let (x, y) = (l.0 as i16 as f32 / k, (l.0 >> 16) as i16 as f32 / k);
        match msg {
            WM_TIMER if w.0 == 1 => self.tick(false),
            WM_CLOSE => self.action(Action::Hide),
            WM_ENDSESSION if w.0 != 0 => self.data.save(),
            WM_POWERBROADCAST => {
                match w.0 as u32 {
                    PBT_APMSUSPEND => {
                        self.sense.suspended_at = Some(GetTickCount64());
                        self.tick(true);
                    }
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL => {
                        if self.sense.suspended_at.is_some() {
                            self.tick(true);
                            self.sense.suspended_at = None;
                        }
                        self.tick(true);
                    }
                    _ => return None,
                }
                return Some(1);
            }
            WM_WTSSESSION_CHANGE => {
                match w.0 as u32 {
                    WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => {
                        self.sense.locked = true
                    }
                    WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => {
                        self.sense.locked = false
                    }
                    _ => {}
                }
                self.tick(true);
            }
            WM_DISPLAYCHANGE => {
                self.layer.reset();
                self.tick(true);
            }
            WM_DPICHANGED => {
                let r = *(l.0 as *const RECT);
                let s = sense::screen_for(win);
                let scale = native::window_scale(s);
                let _ = SetWindowPos(
                    win,
                    None,
                    r.left,
                    r.top,
                    (ui::WIDTH * scale).round() as _,
                    (ui::HEIGHT * scale).round() as _,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                self.shell.layout(scale);
                self.shell.repaint();
            }
            WM_NCHITTEST => {
                let mut p = POINT {
                    x: l.0 as i16 as i32,
                    y: (l.0 >> 16) as i16 as i32,
                };
                let _ = ScreenToClient(win, &mut p);
                if p.y as f32 / k < 62. && p.x as f32 / k < 710. {
                    return Some(HTCAPTION as isize);
                }
                return Some(HTCLIENT as isize);
            }
            WM_COMMAND if l.0 == self.shell.edit.0 as isize && (w.0 >> 16) as u32 == EN_CHANGE => {
                let mut text = [0; 1025];
                let n = GetWindowTextW(self.shell.edit, &mut text);
                self.data.settings.apps = String::from_utf16_lossy(&text[..n as usize]);
                self.data.save();
            }
            WM_SETCURSOR if self.ui.hover.is_some() && l.0 as u16 == HTCLIENT as u16 => {
                let _ = SetCursor(LoadCursorW(None, IDC_HAND).ok());
                return Some(1);
            }
            WM_MOUSEMOVE => {
                let hit = self.ui.hit(x, y);
                if hit != self.ui.hover {
                    self.ui.hover = hit;
                    native::track_leave(win);
                    self.shell.repaint();
                }
            }
            0x02a3 => {
                self.ui.hover = None;
                self.shell.repaint();
            } // WM_MOUSELEAVE
            WM_LBUTTONDOWN => {
                let _ = SetFocus(Some(win));
                self.ui.focus = None;
                self.ui.down = self.ui.hit(x, y);
                if self.ui.down.is_some() {
                    SetCapture(win);
                }
                self.shell.repaint();
            }
            WM_LBUTTONUP => {
                let down = self.ui.down.take();
                let _ = ReleaseCapture();
                if let Some(a) = down.filter(|v| Some(*v) == self.ui.hit(x, y)) {
                    self.action(a);
                }
                self.shell.repaint();
            }
            WM_CAPTURECHANGED => {
                self.ui.down = None;
            }
            WM_KEYDOWN => {
                if l.0 & (1 << 30) != 0 {
                    return Some(0);
                }
                match VIRTUAL_KEY(w.0 as u16) {
                    VK_ESCAPE => self.action(if self.layer.preview.is_some() {
                        Action::Preview
                    } else {
                        Action::Hide
                    }),
                    VK_TAB => {
                        self.ui.tab(GetKeyState(VK_SHIFT.0 as _) < 0);
                        self.shell.repaint();
                    }
                    VK_RETURN | VK_SPACE => {
                        if let Some(a) = self.ui.focus {
                            self.action(a);
                        }
                    }
                    _ => return None,
                }
            }
            REOPEN => self.shell.open(),
            TRAY if l.0 as u32 == WM_LBUTTONUP => self.shell.open(),
            _ if msg == self.shell.restart => {
                self.shell.tray(NIM_ADD, &self.tip);
            }
            _ => return None,
        }
        Some(0)
    }
}

// Never hold an App borrow across DefWindowProc or the native popup's nested
// message pump. Synchronous secondary notifications can safely use Win32 defaults.
unsafe extern "system" fn proc(win: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == TRAY && l.0 as u32 == WM_RBUTTONUP {
        let paused = APP.with_borrow(|app| app.as_ref().is_some_and(|a| a.engine.paused));
        let choice = native::menu(win, paused).unwrap_or(0);
        APP.with_borrow_mut(|app| {
            if let Some(a) = app {
                match choice {
                    1 => a.shell.open(),
                    2 => a.action(Action::Pause),
                    3 => a.action(Action::Preview),
                    4 => PostQuitMessage(0),
                    _ => {}
                }
            }
        });
        return LRESULT(0);
    }
    let response = APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut()?.event(win, msg, w, l));
    match response {
        Some(v) => LRESULT(v),
        None => DefWindowProcW(win, msg, w, l),
    }
}

unsafe fn run() -> Result<()> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if let Ok(win) = FindWindowW(native::MAIN, None) {
        let _ = PostMessageW(Some(win), REOPEN, WPARAM(0), LPARAM(0));
        return Ok(());
    }
    RoInitialize(RO_INIT_SINGLETHREADED)?;
    let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
        dwSize: size_of::<DispatcherQueueOptions>() as _,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_NONE,
    })?;
    let data = Data::load();
    let (mut shell, layer) = Shell::new(Some(proc), &data.settings.apps)?;
    shell.register()?;
    let (win, edit) = (shell.win, shell.edit);
    let mut app = App {
        shell,
        layer,
        data,
        sense: Sense::default(),
        engine: Engine::default(),
        ui: Ui::default(),
        canvas: None,
        saved: GetTickCount64(),
        probe: 0,
        rate: 0,
        tip: String::new(),
    };
    app.tick(true);
    APP.set(Some(app));
    if !std::env::args().any(|a| a == "--tray") {
        let _ = ShowWindow(win, SW_SHOW);
        let _ = InvalidateRect(Some(win), None, false);
    }
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
        if msg.hwnd == edit
            && msg.message == WM_KEYDOWN
            && matches!(
                VIRTUAL_KEY(msg.wParam.0 as u16),
                VK_TAB | VK_RETURN | VK_ESCAPE
            )
        {
            let _ = SetFocus(Some(win));
            if msg.wParam.0 == VK_TAB.0 as usize {
                SendMessageW(win, WM_KEYDOWN, Some(msg.wParam), Some(msg.lParam));
            }
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if let Some(mut app) = APP.take() {
        app.layer.reset();
        app.data.save();
        app.shell.cleanup();
    }
    Ok(())
}

fn main() {
    unsafe {
        if let Err(e) = run() {
            MessageBoxW(
                None,
                &HSTRING::from(format!("Stir 启动失败\n{e}")),
                w!("Stir · 拂散"),
                MB_ICONERROR,
            );
        }
    }
}

#[cfg(test)]
mod windows_tests;
