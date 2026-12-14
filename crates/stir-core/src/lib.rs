//! Deterministic scheduler. All times use one monotonic clock in milliseconds.
//! No OS handles, wall clock, threads or rendering dependencies live here.
mod gesture;
pub use gesture::Wipe;

pub const SECOND: u64 = 1_000;
pub const MINUTE: u64 = 60 * SECOND;
pub const DELAY: u64 = 3 * MINUTE;
pub const BAR: u64 = 14 * SECOND;

#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    pub micro: u64,
    pub rest: u64,
    pub short_idle: u64,
    pub long_idle: u64,
}

impl Default for Rhythm {
    fn default() -> Self {
        Self {
            micro: 20 * MINUTE,
            rest: 60 * MINUTE,
            short_idle: 30 * SECOND,
            long_idle: 5 * MINUTE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub now: u64,
    pub idle: u64,
    /// A media stream or listed foreground app is keeping the session active.
    pub engaged: bool,
    /// Full-screen, presentation, lock screen, etc. Always hides existing fog too.
    pub quiet: bool,
    /// Stable foreground window identity. Zero ignores transient or owned windows.
    pub foreground: usize,
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum Kind {
    Micro,
    Rest,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Change {
    pub active: u64,
    /// Provisional time already counted while an idle streak was too short
    /// to classify. Reclassify it once the user has actually taken a break.
    pub reclassify_idle: u64,
    pub completed: Option<Kind>,
    /// One continuous absence can qualify first as a micro, then as a rest.
    pub upgrade: bool,
}

#[derive(Debug, Default)]
pub struct Engine {
    last: Option<u64>,
    pub micro: u64,
    pub rest: u64,
    pub idle: u64,
    /// Part of this uninterrupted idle streak provisionally counted as work.
    counted_idle: u64,
    resting: Option<Kind>,
    pub paused: bool,
    pub quiet: bool,
    pub engaged: bool,
    pub due: Option<Kind>,
    until: u64,
    appeared: u64,
    initial_strength: f32,
    current: usize,
    candidate: (usize, u64),
    bar_at: Option<u64>,
}

impl Engine {
    pub fn is_resting(&self) -> bool {
        self.resting.is_some()
    }

    pub fn snooze_left(&self, now: u64) -> u64 {
        self.until.saturating_sub(now)
    }

    pub fn bar_age(&self, now: u64) -> Option<u64> {
        self.bar_at
            .map(|at| now.saturating_sub(at))
            .filter(|&age| age < BAR)
    }

    pub fn postpone(&mut self, now: u64) -> bool {
        if self.due.is_none() || self.quiet || self.paused || self.snooze_left(now) != 0 {
            return false;
        }
        self.until = now + DELAY;
        self.bar_at = None;
        true
    }

    pub fn fog(&self, now: u64) -> f32 {
        let Some(kind) = self.due else { return 0. };
        if self.quiet || self.paused || self.snooze_left(now) > 0 {
            return 0.;
        }
        let elapsed = now.saturating_sub(self.appeared) as f32 / 1000.;
        let (start, peak, duration) = match kind {
            Kind::Micro => (0.18, 0.76, 420.),
            Kind::Rest => (0.36, 1., 300.),
        };
        let t = (elapsed / duration).min(1.);
        let fade = (elapsed / 7.).min(1.);
        let ramp = start + (peak - start) * t * (2. - t);
        self.initial_strength
            + fade
                * fade
                * (3. - 2. * fade)
                * (ramp.max(self.initial_strength) - self.initial_strength)
    }

    fn breakpoint(&mut self, s: Sample, eligible: bool) {
        if !eligible {
            self.current = s.foreground;
            self.candidate = (0, 0);
            return;
        }
        // Alt+Tab and taskbar popups are not destinations. Preserve the
        // previous work window while a transient shell surface is foreground.
        if s.foreground == 0 {
            self.candidate = (0, 0);
            return;
        }
        if self.current == 0 || s.foreground == self.current {
            self.current = s.foreground;
            self.candidate = (0, 0);
        } else if self.candidate.0 != s.foreground {
            self.candidate = (s.foreground, s.now);
        } else if s.now.saturating_sub(self.candidate.1) >= 600 {
            self.current = s.foreground;
            self.candidate = (0, 0);
            if self
                .bar_at
                .is_none_or(|at| s.now.saturating_sub(at) >= 4 * MINUTE)
            {
                self.bar_at = Some(s.now);
            }
        }
    }

    pub fn tick(&mut self, r: Rhythm, s: Sample) -> Change {
        let mut change = Change::default();
        let dt = s
            .now
            .saturating_sub(self.last.replace(s.now).unwrap_or(s.now));
        let was_hidden = self.quiet || self.paused || s.now.saturating_sub(dt) < self.until;
        self.quiet = s.quiet;
        self.engaged = s.engaged;
        if self.paused {
            self.bar_at = None;
            self.idle = 0;
            self.counted_idle = 0;
            self.resting = None;
            self.initial_strength = 0.;
            self.appeared = s.now;
            self.current = 0;
            return change;
        }

        // Count only observed idle. An audio stream ending must not suddenly
        // turn an hour of watching a video into an hour of rest.
        let next_idle = if s.engaged {
            0
        } else {
            s.idle.min(self.idle + dt)
        };
        let input = s.engaged || next_idle + 32 < self.idle + dt;
        if input {
            self.resting = None;
            self.counted_idle = 0;
        }
        self.idle = next_idle;

        // Reading still counts until the micro deadline. Timer delivery can be
        // late, so use observed idle, never the polling interval, as evidence.
        if !self.is_resting() {
            self.micro += dt;
            self.rest += dt;
            change.active = dt;
            self.counted_idle = (self.counted_idle + dt).min(self.idle);
        }
        let after_due = self.micro.saturating_sub(r.micro).min(self.counted_idle);
        let long = self.idle >= r.long_idle && self.resting != Some(Kind::Rest);
        let short = !self.is_resting() && self.rest < r.rest && after_due >= r.short_idle;
        if long || short {
            // A micro only consumes the post-deadline portion. If this same
            // absence reaches the long threshold, remove the remainder once.
            let excluded = if long { self.counted_idle } else { after_due };
            self.counted_idle -= excluded;
            change.reclassify_idle = excluded.saturating_sub(change.active);
            change.active = change.active.saturating_sub(excluded);
            self.rest -= excluded;
            self.micro = 0;
            if long {
                change.upgrade = self.resting == Some(Kind::Micro);
                if self.rest >= MINUTE || change.upgrade {
                    change.completed = Some(Kind::Rest);
                }
                self.resting = Some(Kind::Rest);
                self.rest = 0;
                self.until = 0;
            } else {
                self.resting = Some(Kind::Micro);
                change.completed = Some(Kind::Micro);
                if self.due == Some(Kind::Micro) {
                    self.until = 0;
                }
            }
        }
        let due = if self.rest >= r.rest {
            Some(Kind::Rest)
        } else if self.micro >= r.micro {
            Some(Kind::Micro)
        } else {
            None
        };
        let hidden = self.quiet || s.now < self.until || due.is_none();
        let reset = self.due != due || was_hidden || hidden;
        if reset {
            self.initial_strength = if !was_hidden
                && !hidden
                && self.due == Some(Kind::Micro)
                && due == Some(Kind::Rest)
            {
                self.fog(s.now)
            } else {
                0.
            };
            self.appeared = s.now;
            self.bar_at = None;
        }
        self.due = due;
        self.breakpoint(s, !reset);
        change
    }
}

#[cfg(test)]
mod tests;
