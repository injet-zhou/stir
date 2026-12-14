use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};
use stir_core::{Change, Kind, Rhythm, MINUTE, SECOND};
use windows::{
    core::HSTRING,
    Win32::{Storage::FileSystem::*, System::SystemInformation::GetLocalTime},
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub micro: u32,
    pub rest: u32,
    pub short_idle: u32,
    pub long_idle: u32,
    pub style: u8,
    pub audio: bool,
    pub quiet_when_busy: bool,
    pub apps: String,
}
impl Default for Settings {
    fn default() -> Self {
        let r = Rhythm::default();
        Self {
            micro: (r.micro / MINUTE) as u32,
            rest: (r.rest / MINUTE) as u32,
            short_idle: (r.short_idle / SECOND) as u32,
            long_idle: (r.long_idle / MINUTE) as u32,
            style: 0,
            audio: true,
            // Some desktops report QUNS_BUSY even with a normal window in front.
            quiet_when_busy: false,
            apps: String::new(),
        }
    }
}
impl Settings {
    pub fn rhythm(&self) -> Rhythm {
        Rhythm {
            micro: self.micro as u64 * MINUTE,
            rest: self.rest as u64 * MINUTE,
            short_idle: self.short_idle as u64 * SECOND,
            long_idle: self.long_idle as u64 * MINUTE,
        }
    }
    pub fn normalize(&mut self) {
        self.micro = self.micro.clamp(5, 60);
        self.rest = self.rest.clamp(self.micro + 5, 180);
        self.short_idle = self.short_idle.clamp(10, 90);
        self.long_idle = self.long_idle.clamp(2, 20);
        self.style = self.style.min(2);
    }
    pub fn adjust(&mut self, index: usize, amount: i32) {
        let (field, step) = match index {
            0 => (&mut self.micro, 5),
            1 => (&mut self.rest, 5),
            2 => (&mut self.short_idle, 5),
            _ => (&mut self.long_idle, 1),
        };
        *field = field.saturating_add_signed(amount * step);
        self.normalize();
    }
    pub fn matches(&self, name: &str) -> bool {
        self.apps
            .split([',', '，', ';', '；', '\n'])
            .map(str::trim)
            .any(|app| !app.is_empty() && name.eq_ignore_ascii_case(app))
    }
}

#[derive(Default, Serialize, Deserialize, Clone, Copy)]
#[serde(default)]
pub struct Day {
    pub id: i32,
    pub active: u64,
    pub micro: u32,
    pub rest: u32,
    pub wipes: u32,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub settings: Settings,
    pub days: Vec<Day>,
    #[serde(skip)]
    pub error: bool,
    #[serde(skip)]
    credit_day: Option<i32>,
}

// Gregorian ordinal for rolling seven-day statistics, including DST changes.
fn ordinal(year: i32, month: i32, day: i32) -> i32 {
    let y = year - i32::from(month < 3);
    let m = if month < 3 { month + 9 } else { month - 3 };
    y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day
}
pub fn today() -> (i32, usize) {
    let t = unsafe { GetLocalTime() };
    (
        ordinal(t.wYear.into(), t.wMonth.into(), t.wDay.into()),
        t.wDayOfWeek as usize,
    )
}

fn path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Stir")
        .join("settings.json")
}

impl Data {
    pub fn load() -> Self {
        if cfg!(feature = "demo") {
            return Self::default();
        }
        let mut data: Self = fs::read(path())
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        data.settings.normalize();
        data
    }
    pub fn save(&mut self) {
        if !cfg!(feature = "demo") {
            self.error = self.write().is_err();
        }
    }
    fn write(&self) -> io::Result<()> {
        let path = path();
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        unsafe {
            MoveFileExW(
                &HSTRING::from(tmp.as_os_str()),
                &HSTRING::from(path.as_os_str()),
                MOVEFILE_REPLACE_EXISTING,
            )?;
        }
        Ok(())
    }
    pub fn day(&mut self, id: i32) -> &mut Day {
        if !self.days.iter().any(|d| d.id == id) {
            self.days.push(Day {
                id,
                ..Day::default()
            });
        }
        self.days.iter_mut().find(|d| d.id == id).unwrap()
    }
    pub fn record(&mut self, id: i32, c: Change) {
        self.days.retain(|d| d.id <= id && d.id > id - 7);
        let active = &mut self.day(id).active;
        let prior = c.reclassify_idle.saturating_sub(*active);
        *active = active.saturating_sub(c.reclassify_idle) + c.active;
        if prior > 0 {
            if let Some(yesterday) = self.days.iter_mut().find(|v| v.id == id - 1) {
                yesterday.active = yesterday.active.saturating_sub(prior);
            }
        }
        match c.completed {
            Some(Kind::Micro) => {
                self.day(id).micro += 1;
                self.credit_day = Some(id);
            }
            Some(Kind::Rest) => {
                if c.upgrade {
                    if let Some(d) = self.days.iter_mut().find(|v| Some(v.id) == self.credit_day) {
                        d.micro = d.micro.saturating_sub(1);
                    }
                }
                self.day(id).rest += 1;
                self.credit_day = None;
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn midnight_and_leap_days() {
        assert_eq!(ordinal(2026, 1, 1) - ordinal(2025, 12, 31), 1);
        assert_eq!(ordinal(2024, 3, 1) - ordinal(2024, 2, 28), 2);
        let mut data = Data::default();
        data.record(
            10,
            Change {
                completed: Some(Kind::Micro),
                ..Change::default()
            },
        );
        data.record(
            11,
            Change {
                completed: Some(Kind::Rest),
                upgrade: true,
                ..Change::default()
            },
        );
        assert_eq!((data.day(10).micro, data.day(11).rest), (0, 1));
    }
    #[test]
    fn continuous_absence_across_a_deadline_is_only_counted_once() {
        let mut data = Data::default();
        let mut engine = stir_core::Engine::default();
        let r = data.settings.rhythm();
        for second in 0u64..=1380 {
            let c = engine.tick(
                r,
                stir_core::Sample {
                    now: second * SECOND,
                    idle: second.saturating_sub(1080) * SECOND,
                    ..Default::default()
                },
            );
            data.record(1, c);
            if second == 1230 {
                let d = data.day(1);
                assert_eq!((d.active, d.micro, d.rest), (20 * MINUTE, 1, 0));
            }
        }
        let d = data.day(1);
        assert_eq!((d.active, d.micro, d.rest), (18 * MINUTE, 0, 1));
    }
    #[test]
    fn whitelist_matches_whole_executable_names() {
        let s = Settings {
            apps: "player.exe, 会议.exe；zoom.exe".into(),
            ..Settings::default()
        };
        assert!(s.matches("ZOOM.EXE") && s.matches("会议.exe"));
        assert!(!s.matches("myplayer.exe"));
    }
}
