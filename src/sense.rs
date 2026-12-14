use crate::{data::Settings, fog::Screen};
use stir_core::Sample;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::{Com::*, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiet {
    Away,
    Fullscreen,
    Presentation,
    Busy,
    System,
}

// Prioritize concrete signals over generic busy so preview cannot accidentally
// override an actual full-screen or presentation session.
fn quiet_reason(
    state: Option<QUERY_USER_NOTIFICATION_STATE>,
    away: bool,
    covers_monitor: bool,
    quiet_when_busy: bool,
) -> Option<Quiet> {
    match state {
        _ if away => Some(Quiet::Away),
        Some(QUNS_NOT_PRESENT) => Some(Quiet::Away),
        Some(QUNS_PRESENTATION_MODE) => Some(Quiet::Presentation),
        Some(QUNS_RUNNING_D3D_FULL_SCREEN) => Some(Quiet::Fullscreen),
        _ if covers_monitor => Some(Quiet::Fullscreen),
        Some(QUNS_BUSY) => quiet_when_busy.then_some(Quiet::Busy),
        Some(QUNS_ACCEPTS_NOTIFICATIONS | QUNS_APP) => None,
        _ => Some(Quiet::System),
    }
}

#[derive(Default)]
pub struct Sense {
    pub locked: bool,
    pub suspended_at: Option<u64>,
    pub quiet: Option<Quiet>,
    pub protected: bool,
    pub sound: bool,
    meters: Vec<IAudioMeterInformation>,
    refresh: u64,
    until: u64,
    pid: u32,
    name: String,
}

unsafe fn output_meters() -> Vec<IAudioMeterInformation> {
    let Ok(devices): Result<IMMDeviceEnumerator> =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    else {
        return vec![];
    };
    [eMultimedia, eCommunications]
        .iter()
        .filter_map(|role| {
            devices
                .GetDefaultAudioEndpoint(eRender, *role)
                .ok()?
                .Activate(CLSCTX_ALL, None)
                .ok()
        })
        .collect()
}

unsafe fn exe(pid: u32) -> String {
    let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return String::new();
    };
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_FORMAT(0),
        PWSTR(buf.as_mut_ptr()),
        &mut len,
    );
    let _ = CloseHandle(process);
    if ok.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .into()
}

pub unsafe fn screen_for(hwnd: HWND) -> Screen {
    let monitor = if hwnd.is_invalid() {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
    } else {
        MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(monitor, &mut info);
    let r = info.rcMonitor;
    let (mut x, mut y) = (96, 96);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    Screen {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
        scale: x.max(96) as f32 / 96.,
    }
}

unsafe fn shell_window(hwnd: HWND) -> bool {
    let mut class = [0; 64];
    let n = GetClassNameW(hwnd, &mut class);
    matches!(
        String::from_utf16_lossy(&class[..n as usize]).as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "MultitaskingViewFrame"
            | "#32768"
    )
}

/// Additional borderless check catches full-screen video that the shell can miss.
unsafe fn fullscreen(hwnd: HWND, screen: Screen) -> bool {
    let mut r = RECT::default();
    if hwnd.is_invalid() || GetWindowRect(hwnd, &mut r).is_err() {
        return false;
    }
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    let borderless = style & WS_CAPTION.0 != WS_CAPTION.0;
    borderless
        && r.left <= screen.x
        && r.top <= screen.y
        && r.right >= screen.x + screen.width
        && r.bottom >= screen.y + screen.height
}

impl Sense {
    pub unsafe fn sample(&mut self, now: u64, prefs: &Settings) -> (Sample, Screen) {
        let win = GetForegroundWindow();
        let shell = win.is_invalid() || shell_window(win);
        let screen = screen_for(if shell { HWND::default() } else { win });
        self.quiet = quiet_reason(
            SHQueryUserNotificationState().ok(),
            self.locked || self.suspended_at.is_some(),
            !shell && fullscreen(win, screen),
            prefs.quiet_when_busy,
        );
        let away = self.quiet == Some(Quiet::Away);
        let mut li = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as _,
            ..Default::default()
        };
        let idle = if GetLastInputInfo(&mut li).as_bool() {
            // dwTime wraps every 49.7 days.
            let delta = (now as u32).wrapping_sub(li.dwTime);
            if delta > u32::MAX - 5000 {
                0
            } else {
                delta as u64
            }
        } else {
            0
        };
        // A key used to wake Windows may have already reset GetLastInputInfo.
        // Only the explicit suspend event justifies counting that gap as idle.
        let idle = idle.max(
            self.suspended_at
                .map_or(0, |start| now.saturating_sub(start)),
        );
        if prefs.audio && !away {
            if now >= self.refresh {
                self.meters = output_meters();
                self.refresh = now + 30_000;
            }
            if self
                .meters
                .iter()
                .any(|m| m.GetPeakValue().unwrap_or(0.) > 0.002)
            {
                self.until = now + 8_000;
            }
        } else {
            self.until = 0;
        }
        self.sound = self.until > now;
        self.protected = false;
        if !away && !shell && !prefs.apps.is_empty() {
            let mut pid = 0;
            GetWindowThreadProcessId(win, Some(&mut pid));
            if pid != self.pid {
                self.pid = pid;
                self.name = exe(pid);
            }
            self.protected = prefs.matches(&self.name);
        }
        (
            Sample {
                now,
                idle,
                quiet: self.quiet.is_some(),
                engaged: self.sound || self.protected,
                foreground: if shell { 0 } else { win.0 as usize },
            },
            screen,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stir_core::{Engine, Kind, SECOND};

    #[test]
    fn ordinary_busy_desktop_allows_both_breaks_and_respects_opt_in() {
        let settings = Settings::default();
        let r = settings.rhythm();
        let mut engine = Engine::default();
        let sample = |now, enabled| Sample {
            now,
            quiet: quiet_reason(Some(QUNS_BUSY), false, false, enabled).is_some(),
            ..Sample::default()
        };
        engine.tick(r, sample(0, settings.quiet_when_busy));
        engine.tick(r, sample(r.micro, settings.quiet_when_busy));
        assert_eq!(engine.due, Some(Kind::Micro));
        assert!(engine.fog(r.micro + 7 * SECOND) > 0.);
        engine.tick(r, sample(r.rest, true));
        assert_eq!(engine.due, Some(Kind::Rest));
        assert_eq!(engine.fog(r.rest + SECOND), 0.);
        assert_eq!(
            quiet_reason(Some(QUNS_BUSY), false, false, true),
            Some(Quiet::Busy)
        );
        let resume = r.rest + 2 * SECOND;
        engine.tick(r, sample(resume, settings.quiet_when_busy));
        assert_eq!(engine.due, Some(Kind::Rest));
        assert_eq!(engine.fog(resume), 0.);
        assert!(engine.fog(resume + 7 * SECOND) >= 0.36);
    }

    #[test]
    fn explicit_silence_survives_busy_preference() {
        for enabled in [false, true] {
            for (state, away, full, expected) in [
                (QUNS_BUSY, true, false, Quiet::Away),
                (QUNS_BUSY, false, true, Quiet::Fullscreen),
                (QUNS_ACCEPTS_NOTIFICATIONS, false, true, Quiet::Fullscreen),
                (
                    QUNS_RUNNING_D3D_FULL_SCREEN,
                    false,
                    false,
                    Quiet::Fullscreen,
                ),
                (QUNS_PRESENTATION_MODE, false, false, Quiet::Presentation),
                (QUNS_NOT_PRESENT, false, false, Quiet::Away),
                (QUNS_QUIET_TIME, false, false, Quiet::System),
            ] {
                assert_eq!(
                    quiet_reason(Some(state), away, full, enabled),
                    Some(expected)
                );
            }
            assert_eq!(
                quiet_reason(None, false, false, enabled),
                Some(Quiet::System)
            );
        }
    }
}
