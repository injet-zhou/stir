mod canvas;
use crate::data::{today, Data, Day};
use crate::sense::Quiet;
pub use canvas::{Canvas, Rect};
use stir_core::{Engine, Kind, MINUTE};

pub const WIDTH: f32 = 808.;
pub const HEIGHT: f32 = 562.;
const INK: u32 = 0x163c39;
const GREEN: u32 = 0x186760;
const SUB: u32 = 0x5d7571;
const DIV: u32 = 0xe1e8e4;
pub const BG: u32 = 0xfafbf8;
const RAIL: u32 = 0xeef3ee;
const WHITE: u32 = 0xffffff;
const DIM: u32 = 0xdbebe3;
pub const BAR_BG: u32 = 0x183e3d;
const STYLES: [&str; 3] = ["冬窗凝露", "微霜磨砂", "呼吸柔焦"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Page(usize),
    Pause,
    Preview,
    Style(u8),
    Adjust(usize, i32),
    Audio,
    Busy,
    Minimize,
    Hide,
    Edit,
}
#[derive(Default)]
pub struct Ui {
    pub page: usize,
    pub hover: Option<Action>,
    pub focus: Option<Action>,
    pub down: Option<Action>,
    pub hits: Vec<(Rect, Action)>,
}
pub struct Model<'a> {
    pub engine: &'a Engine,
    pub data: &'a Data,
    pub now: u64,
    pub preview: bool,
    pub quiet: Option<Quiet>,
    pub notice: &'a str,
}

pub fn quiet_label(reason: Quiet) -> &'static str {
    match reason {
        Quiet::Busy => "系统忙碌，雾气已暂停",
        Quiet::Fullscreen => "全屏中，雾气已暂停",
        Quiet::Presentation => "演示中，雾气已暂停",
        Quiet::Away => "屏幕未激活，雾气已暂停",
        Quiet::System => "系统静默，雾气已暂停",
    }
}

pub fn duration(ms: u64) -> String {
    let n = ms.div_ceil(1000);
    format!("{:02}:{:02}", n / 60, n % 60)
}

pub fn countdown(engine: &Engine, data: &Data, now: u64) -> (&'static str, u64) {
    let r = data.settings.rhythm();
    let delay = engine.snooze_left(now);
    if delay > 0 {
        return ("雾气已延后", delay);
    }
    match engine.due {
        Some(Kind::Rest) => (
            "长休息已到 · 起身走走吧",
            engine.rest.saturating_sub(r.rest),
        ),
        Some(Kind::Micro) => (
            "微休息已到 · 让眼睛歇一歇",
            engine.micro.saturating_sub(r.micro),
        ),
        None => {
            let short = r.micro.saturating_sub(engine.micro);
            let long = r.rest.saturating_sub(engine.rest);
            if long <= short {
                ("距离长休息", long)
            } else {
                ("距离微休息", short)
            }
        }
    }
}

fn waves(c: &Canvas, x: f32, y: f32, scale: f32, col: u32) {
    for j in [-1., 0., 1.] {
        let pt = |i: usize| {
            let t = i as f32 / 22. - 0.5;
            (
                x + (t - j * 0.048) * scale,
                y + (j * 0.253 - (t * 5.5).sin() * 0.087) * scale,
            )
        };
        for i in 0..=22 {
            let (a, b) = pt(i);
            c.circle(a, b, scale * 0.062, col, 0.);
        }
    }
}

impl Ui {
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .find(|([a, b, w, h], _)| x >= *a && x < *a + w && y >= *b && y < *b + h)
            .map(|(_, a)| *a)
    }
    pub fn tab(&mut self, back: bool) {
        let n = self.hits.len();
        if n == 0 {
            return;
        }
        let index = self
            .hits
            .iter()
            .position(|(_, a)| Some(*a) == self.focus)
            .map(|i| if back { (i + n - 1) % n } else { (i + 1) % n })
            .unwrap_or(if back { n - 1 } else { 0 });
        self.focus = Some(self.hits[index].1);
    }
    fn hot(&mut self, b: Rect, a: Action) -> bool {
        self.hits.push((b, a));
        Some(a) == self.hover || Some(a) == self.focus
    }
    pub fn draw(&mut self, c: &Canvas, m: &Model) {
        self.hits.clear();
        c.fill([0., 0., 158., HEIGHT], 0., RAIL);
        waves(c, 39., 41., 24., GREEN);
        c.label("Stir", [62., 16., 86., 47.], 27, 650, INK, false);
        for (i, (icon, name)) in [
            ("\u{e823}", "此刻"),
            ("\u{e9d2}", "休息记录"),
            ("\u{e713}", "偏好设置"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 96. + i as f32 * 52.;
            let b = [14., y, 130., 42.];
            let hot = self.hot(b, Action::Page(i));
            let selected = self.page == i;
            let col = if selected { GREEN } else { SUB };
            if hot || selected {
                c.fill(b, 11., if selected { 0xd4e6dc } else { 0xe4ece5 })
            }
            c.icon(icon, 38., y + 21., 17, col);
            c.label(
                name,
                [58., y, 86., 42.],
                14,
                if selected { 600 } else { 400 },
                col,
                false,
            );
        }
        let state = if m.data.error {
            "保存失败"
        } else if m.engine.paused {
            "计时已暂停"
        } else if m.engine.quiet {
            "静默中"
        } else if m.engine.engaged {
            "媒体活跃"
        } else if m.engine.is_resting() {
            "休息中"
        } else {
            "计时中"
        };
        let dot = if m.data.error {
            0xc16348
        } else if m.engine.paused || m.engine.quiet {
            0x94a6a3
        } else {
            0x469572
        };
        c.circle(33., 519., 4., dot, 0.);
        c.label(state, [47., 502., 107., 34.], 13, 400, SUB, false);
        c.label(
            ["此刻", "休息记录", "偏好设置"][self.page],
            [190., 16., 260., 44.],
            20,
            600,
            INK,
            false,
        );
        for (a, x, icon) in [
            (Action::Minimize, 721., "\u{e921}"),
            (Action::Hide, 763., "\u{e8bb}"),
        ] {
            let b = [x, 12., 34., 32.];
            if self.hot(b, a) {
                c.fill(b, 8., if a == Action::Hide { 0xf5dfda } else { RAIL });
            }
            c.icon(icon, x + 17., 28., 12, SUB);
        }
        match self.page {
            0 => self.home(c, m),
            1 => self.history(c, m),
            _ => self.settings(c, m),
        }
        if let Some((b, _)) = self.hits.iter().find(|(_, a)| Some(*a) == self.focus) {
            c.outline(
                [b[0] - 2., b[1] - 2., b[2] + 4., b[3] + 4.],
                10.,
                GREEN,
                1.5,
            );
        }
    }
    fn home(&mut self, c: &Canvas, m: &Model) {
        let e = m.engine;
        let prefs = &m.data.settings;
        c.image(0, 190., 74.);
        // Two distant birds, above the tree line.
        for (x, y, k) in [(543., 136., 1.), (560., 129., 0.62), (527., 144., 0.46)] {
            for sign in [-1., 1.] {
                let f = |t: f32| (x + sign * k * t * 5., y - k * t * (5. - 3. * t));
                for j in 0..6 {
                    let (a, b) = f(j as f32 / 6.);
                    let (u, v) = f((j + 1) as f32 / 6.);
                    c.line([a, b, u, v], 0x43665f, 1.);
                }
            }
        }
        let (label, left) = countdown(e, m.data, m.now);
        let overdue = e.due.is_some() && e.snooze_left(m.now) == 0;
        c.label(
            if e.paused { "计时已暂停" } else { label },
            [220., 99., 248., 24.],
            14,
            500,
            0x345f56,
            false,
        );
        let digits = if overdue {
            format!("+{}", duration(left))
        } else {
            duration(left)
        };
        c.label(
            &digits,
            [216., 118., 296., 85.],
            if digits.len() > 5 { 53 } else { 64 },
            350,
            INK,
            false,
        );
        let sub = if let Some(reason) = m.quiet.filter(|_| overdue && !e.paused) {
            quiet_label(reason).to_owned()
        } else if e.due == Some(Kind::Rest) {
            format!("连续离开键鼠 {} 分钟后重置", prefs.long_idle)
        } else if e.due == Some(Kind::Micro) {
            format!("连续离开键鼠 {} 秒后重置", prefs.short_idle)
        } else if label == "距离长休息" {
            format!("这次休息 {} 分钟", prefs.long_idle)
        } else {
            format!(
                "长休息还有 {} 分钟",
                prefs.rhythm().rest.saturating_sub(e.rest).div_ceil(MINUTE)
            )
        };
        c.label(&sub, [220., 201., 302., 25.], 13, 400, 0x406963, false);
        let b = [220., 249., 118., 39.];
        let hot = self.hot(b, Action::Pause);
        c.fill(
            b,
            20.,
            if self.down == Some(Action::Pause) {
                INK
            } else if hot {
                0x297d74
            } else {
                GREEN
            },
        );
        c.icon(
            if e.paused { "\u{e768}" } else { "\u{e769}" },
            243.,
            268.5,
            14,
            WHITE,
        );
        c.label(
            if e.paused {
                "继续计时"
            } else {
                "暂停计时"
            },
            [260., 249., 72., 39.],
            13,
            500,
            WHITE,
            false,
        );

        c.label("雾面质感", [190., 335., 180., 36.], 16, 600, INK, false);
        let b = [668., 337., 108., 33.];
        let hot = self.hot(b, Action::Preview);
        c.fill(b, 16.5, if hot { DIM } else { RAIL });
        c.icon(
            if m.preview { "\u{e71a}" } else { "\u{e890}" },
            689.,
            353.,
            15,
            GREEN,
        );
        c.label(
            if m.preview {
                "结束预览"
            } else {
                "预览雾气"
            },
            [705., 337., 70., 33.],
            13,
            500,
            GREEN,
            false,
        );
        for (i, label) in STYLES.iter().enumerate() {
            let x = 190. + i as f32 * 201.;
            let selected = prefs.style == i as u8;
            let hot = self.hot([x, 386., 184., 108.], Action::Style(i as u8));
            c.image(1 + i, x, 386.);
            if selected || hot {
                c.outline(
                    [x - 3., 383., 190., 78.],
                    14.,
                    if selected { GREEN } else { 0x96b5ab },
                    if selected { 2. } else { 1. },
                );
            }
            if selected {
                c.circle(x + 165., 405., 10., WHITE, 0.);
                c.icon("\u{e73e}", x + 165., 405., 12, GREEN);
            }
            c.label(
                label,
                [x, 464., 184., 33.],
                14,
                if selected { 600 } else { 400 },
                if selected { GREEN } else { INK },
                true,
            );
        }
        c.icon("\u{e946}", 199., 525., 15, SUB);
        let hint = if m.quiet == Some(Quiet::Busy) {
            "Windows 报告忙碌。要恢复雾气，请在偏好设置中关闭「系统忙碌时静默」。"
        } else if let Some(reason) = m.quiet {
            quiet_label(reason)
        } else if !m.notice.is_empty() {
            m.notice
        } else if m.preview {
            "预览约 20 秒，试试在屏幕侧边停留后按住擦拭。"
        } else {
            "起雾后，在屏幕左侧或右侧稍停，按住水滴来回擦拭可延后 3 分钟。"
        };
        c.label(hint, [216., 508., 560., 34.], 12, 400, SUB, false);
    }

    fn history(&mut self, c: &Canvas, m: &Model) {
        let (id, weekday) = today();
        let day = |key: i32| {
            m.data
                .days
                .iter()
                .find(|d| d.id == key)
                .copied()
                .unwrap_or_default()
        };
        let d = day(id);
        let minutes = d.active / MINUTE;
        c.fill([190., 74., 586., 128.], 18., 0xe1eee6);
        for (i, (key, value)) in [
            (
                "今日计时",
                format!("{:02}:{:02}", minutes / 60, minutes % 60),
            ),
            ("微休息", d.micro.to_string()),
            ("长休息", d.rest.to_string()),
            ("擦拭延后", d.wipes.to_string()),
        ]
        .iter()
        .enumerate()
        {
            let x = 218. + i as f32 * 146.;
            c.label(key, [x, 94., 114., 32.], 13, 400, SUB, false);
            c.label(value, [x, 126., 122., 56.], 34, 500, INK, false);
        }
        c.label("近七天", [190., 222., 200., 36.], 16, 600, INK, false);
        for (x, color, key) in [(595., 0x82b7a9, "微休息"), (699., GREEN, "长休息")] {
            c.circle(x, 240., 4., color, 0.);
            c.label(key, [x + 12., 222., 74., 36.], 13, 400, SUB, false);
        }
        let days: [Day; 7] = std::array::from_fn(|i| day(id + i as i32 - 6));
        let max = days
            .iter()
            .map(|d| d.micro + d.rest)
            .max()
            .unwrap()
            .max(4)
            .next_multiple_of(4);
        let k = 153. / max as f32;
        for i in 0..=4 {
            let y = 453. - i as f32 * 38.25;
            c.label(
                &(i * max / 4).to_string(),
                [186., y - 12., 30., 24.],
                12,
                400,
                SUB,
                true,
            );
            c.line([224., y, 776., y], DIV, 1.);
        }
        for (i, d) in days.iter().enumerate() {
            let x = 262. + i as f32 * 79.;
            let h = d.micro as f32 * k;
            let r = d.rest as f32 * k;
            if h > 0. {
                c.fill([x - 13., 453. - h, 26., h], 4., 0x82b7a9);
            }
            if r > 0. {
                c.fill([x - 13., 453. - h - r, 26., r], 4., GREEN);
            }
            let label = if i == 6 {
                "今天"
            } else {
                ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][(weekday + i + 1) % 7]
            };
            c.label(
                label,
                [x - 32., 462., 64., 32.],
                12,
                if i == 6 { 600 } else { 400 },
                if i == 6 { GREEN } else { SUB },
                true,
            );
        }
        c.label(
            "计时满 1 分钟后才记录休息。同一次离座只计最长的一次，记录仅保存在本机。",
            [190., 505., 590., 36.],
            12,
            400,
            SUB,
            false,
        );
    }
    fn settings(&mut self, c: &Canvas, m: &Model) {
        let s = &m.data.settings;
        c.label("休息节奏", [190., 63., 190., 32.], 15, 600, GREEN, false);
        for (i, (name, number, unit)) in [
            ("微休息间隔", s.micro, "分钟"),
            ("长休息间隔", s.rest, "分钟"),
            ("微休息到点后所需空闲", s.short_idle, "秒"),
            ("长休息所需空闲", s.long_idle, "分钟"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 98. + i as f32 * 43.;
            c.label(name, [190., y, 260., 40.], 14, 400, INK, false);
            c.label(
                &format!("{number} {unit}"),
                [646., y, 94., 40.],
                14,
                500,
                INK,
                true,
            );
            for (j, x, icon) in [(-1, 614., "\u{e738}"), (1, 743., "\u{e710}")] {
                let b = [x, y + 4., 32., 32.];
                let hot = self.hot(b, Action::Adjust(i, j));
                c.fill(b, 9., if hot { DIM } else { RAIL });
                c.icon(icon, x + 16., y + 20., 13, GREEN);
            }
            c.line([190., y + 41., 776., y + 41.], DIV, 1.);
        }
        c.label("系统感知", [190., 278., 240., 32.], 15, 600, GREEN, false);
        for (y, action, on, title, hint) in [
            (
                311.,
                Action::Busy,
                s.quiet_when_busy,
                "系统忙碌时静默",
                "关闭后仍会避开检测到的全屏窗口、演示模式与锁屏。",
            ),
            (
                370.,
                Action::Audio,
                s.audio,
                "播放音频时继续计时",
                "检测系统输出音量，适用于视频与会议。背景音乐也会继续计时。",
            ),
        ] {
            c.label(title, [190., y, 450., 28.], 14, 400, INK, false);
            c.label(hint, [190., y + 25., 525., 24.], 12, 400, SUB, false);
            let b = [730., y + 11., 46., 26.];
            let hot = self.hot(b, action);
            c.fill(
                b,
                13.,
                if on {
                    if hot {
                        0x37897b
                    } else {
                        GREEN
                    }
                } else {
                    0x9baea9
                },
            );
            c.circle(if on { 763. } else { 743. }, y + 24., 10., WHITE, 0.);
        }
        c.label(
            "这些应用在前台时也继续计时",
            [190., 431., 500., 32.],
            14,
            400,
            INK,
            false,
        );
        self.hot([190., 466., 586., 38.], Action::Edit);
        c.fill([190., 466., 586., 38.], 8., WHITE);
        c.outline([190., 466., 586., 38.], 8., 0xcbd9d2, 1.);
        c.label(
            "填写进程名，用逗号分隔，例如  Zoom.exe, vlc.exe。更改自动保存。",
            [190., 507., 590., 30.],
            12,
            400,
            SUB,
            false,
        );
    }
}

pub fn strip(c: &Canvas, e: &Engine, d: &Data, wiped: bool) {
    waves(c, 26., 26., 18., 0xa8d8c6);
    let label = if wiped {
        "已延后 3 分钟，让手头的事收个尾。".to_owned()
    } else if e.due == Some(Kind::Rest) {
        format!("起来走走吧，离开键鼠 {} 分钟", d.settings.long_idle)
    } else {
        format!("看看远处吧，离开键鼠 {} 秒", d.settings.short_idle)
    };
    c.label(&label, [53., 0., 269., 52.], 14, 500, 0xf1f8f3, false);
}
pub fn handle(c: &Canvas, progress: f32) {
    // A drop with the water level following the gesture.
    for sign in [-1., 1.] {
        let pt = |t: f32| {
            let k = 1. - t;
            (
                22. + sign * (3. * k * k * t * 4. + 3. * k * t * t * 17.),
                k * k * k * 15. + 3. * k * k * t * 23. + 3. * k * t * t * 37. + t * t * t * 38.,
            )
        };
        for i in 0..28 {
            let (x, y) = pt(i as f32 / 28.);
            let (a, b) = pt((i + 1) as f32 / 28.);
            c.line([x, y, a, b], 0xd0f2eb, 1.9);
            if y > 38. - progress * 23. {
                c.line([22., y, x, y], 0x94d9c5, 1.6);
            }
        }
    }
    c.circle(18.5, 29., 1.4, WHITE, 0.);
    if progress > 0. {
        c.fill([8., 48., 28., 3.], 1.5, 0x70938b);
        c.fill([8., 48., 28. * progress, 3.], 1.5, 0xc7f4dd);
    }
}

#[cfg(test)]
mod tests;
