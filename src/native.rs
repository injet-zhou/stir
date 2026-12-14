use crate::{
    fog::Screen,
    overlay::{round, Overlay},
    sense, ui,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
        UI::{
            Controls::EM_SETLIMITTEXT, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*,
        },
    },
};

pub const TRAY: u32 = WM_APP + 11;
pub const REOPEN: u32 = WM_APP + 12;
pub const MAIN: PCWSTR = w!("Stir.Main.1");
const AUX: PCWSTR = w!("Stir.Composition.1");

pub struct Shell {
    pub win: HWND,
    pub edit: HWND,
    pub dpi: f32,
    pub restart: u32,
    pub tray: NOTIFYICONDATAW,
    font: HFONT,
}

pub unsafe fn window_scale(s: Screen) -> f32 {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    let m = MonitorFromPoint(POINT { x: s.x, y: s.y }, MONITOR_DEFAULTTONEAREST);
    let _ = GetMonitorInfoW(m, &mut info);
    let r = info.rcWork;
    let k = ((r.bottom - r.top - 14) as f32 / ui::HEIGHT)
        .min((r.right - r.left - 14) as f32 / ui::WIDTH);
    s.scale.min(k).max(0.5)
}

impl Shell {
    pub unsafe fn new(proc: WNDPROC, apps: &str) -> Result<(Self, Overlay)> {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let get_icon = |size| {
            LoadImageW(
                Some(instance),
                PCWSTR(1 as _),
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            )
            .map(|v| HICON(v.0))
        };
        let icon = get_icon(32)?;
        let small = get_icon(GetSystemMetrics(SM_CXSMICON))?;
        for class in [MAIN, AUX] {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as _,
                lpfnWndProc: proc,
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: icon,
                hIconSm: small,
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        let s = sense::screen_for(HWND::default());
        let k = window_scale(s);
        let w = (ui::WIDTH * k).round() as i32;
        let h = (ui::HEIGHT * k).round() as i32;
        let win = CreateWindowExW(
            WS_EX_APPWINDOW,
            MAIN,
            w!("Stir · 拂散"),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            s.x + (s.width - w) / 2,
            s.y + ((s.height - h) / 2 - 18).max(0),
            w,
            h,
            None,
            None,
            Some(instance),
            None,
        )?;
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            &HSTRING::from(apps),
            WS_CHILD | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            100,
            26,
            Some(win),
            None,
            Some(instance),
            None,
        )?;
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(1024)), None);
        let aux = |extra: WINDOW_EX_STYLE| {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | extra,
                AUX,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance),
                None,
            )
        };
        let glass = aux(WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP)?;
        SetLayeredWindowAttributes(glass, COLORREF(0), 255, LWA_ALPHA)?;
        let mut overlay = Overlay::default();
        overlay.glass = glass;
        overlay.strip = aux(WS_EX_TRANSPARENT)?;
        overlay.grip = aux(WINDOW_EX_STYLE(0))?;
        overlay.screen = s;
        let tray = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: win,
            uID: 1,
            uCallbackMessage: TRAY,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
            hIcon: small,
            ..Default::default()
        };
        let mut shell = Self {
            win,
            edit,
            dpi: k * 96.,
            restart: RegisterWindowMessageW(w!("TaskbarCreated")),
            tray,
            font: HFONT::default(),
        };
        shell.layout(k);
        Ok((shell, overlay))
    }

    pub unsafe fn layout(&mut self, k: f32) {
        self.dpi = k * 96.;
        let px = |v: f32| (v * k).round() as i32;
        round(self.win, px(ui::WIDTH), px(ui::HEIGHT), px(32.));
        let _ = SetWindowPos(
            self.edit,
            None,
            px(202.),
            px(475.),
            px(560.),
            px(24.),
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let font = CreateFontW(
            -px(14.),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Microsoft YaHei UI"),
        );
        SendMessageW(
            self.edit,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
        if !self.font.is_invalid() {
            let _ = DeleteObject(self.font.into());
        }
        self.font = font;
    }

    pub unsafe fn tray(&mut self, mode: NOTIFY_ICON_MESSAGE, tip: &str) -> bool {
        self.tray.szTip = [0; 128];
        for (a, b) in self.tray.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
            *a = b;
        }
        Shell_NotifyIconW(mode, &self.tray).as_bool()
    }

    pub unsafe fn open(&self) {
        if IsIconic(self.win).as_bool() {
            let _ = ShowWindow(self.win, SW_RESTORE);
        } else {
            let _ = ShowWindow(self.win, SW_SHOW);
        }
        let _ = SetForegroundWindow(self.win);
        self.repaint();
    }
    pub unsafe fn repaint(&self) {
        let _ = InvalidateRect(Some(self.win), None, false);
    }
    pub unsafe fn register(&mut self) -> Result<()> {
        let _ = WTSRegisterSessionNotification(self.win, NOTIFY_FOR_THIS_SESSION);
        if !self.tray(NIM_ADD, "Stir · 拂散") {
            return Err(Error::new(E_FAIL, "无法创建托盘图标。"));
        }
        Ok(())
    }
    pub unsafe fn cleanup(&mut self) {
        let _ = WTSUnRegisterSessionNotification(self.win);
        self.tray(NIM_DELETE, "");
        let _ = KillTimer(Some(self.win), 1);
        let _ = DestroyWindow(self.win);
        let _ = DeleteObject(self.font.into());
    }
}

pub unsafe fn menu(win: HWND, paused: bool) -> Result<u32> {
    let popup = CreatePopupMenu()?;
    AppendMenuW(popup, MF_STRING, 1, w!("打开 Stir"))?;
    AppendMenuW(
        popup,
        MF_STRING,
        2,
        if paused {
            w!("继续计时")
        } else {
            w!("暂停计时")
        },
    )?;
    AppendMenuW(popup, MF_STRING, 3, w!("预览雾气"))?;
    AppendMenuW(popup, MF_SEPARATOR, 0, None)?;
    AppendMenuW(popup, MF_STRING, 4, w!("退出"))?;
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(win);
    let choice = TrackPopupMenu(
        popup,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
        p.x,
        p.y,
        None,
        win,
        None,
    );
    let _ = PostMessageW(Some(win), WM_NULL, WPARAM(0), LPARAM(0));
    DestroyMenu(popup)?;
    Ok(choice.0 as u32)
}

pub unsafe fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as _,
        hwndTrack: hwnd,
        dwFlags: TME_LEAVE,
        dwHoverTime: 0,
    };
    let _ = TrackMouseEvent(&mut t);
}
