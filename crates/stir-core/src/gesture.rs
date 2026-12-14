/// A deliberate drag needs time, travel AND displacement. All positions in DIPs.
#[derive(Debug)]
pub struct Wipe {
    start: u64,
    origin: (f32, f32),
    last: (f32, f32),
    distance: f32,
    span: f32,
}

impl Wipe {
    pub fn new(now: u64, point: (f32, f32)) -> Self {
        Self {
            start: now,
            origin: point,
            last: point,
            distance: 0.,
            span: 0.,
        }
    }

    pub fn step(&mut self, now: u64, (x, y): (f32, f32)) -> f32 {
        let delta = (x - self.last.0).hypot(y - self.last.1);
        if delta >= 2. {
            self.distance += delta.min(48.);
            self.span = self.span.max((x - self.origin.0).hypot(y - self.origin.1));
            self.last = (x, y);
        }
        (now.saturating_sub(self.start) as f32 / 950.)
            .min(self.distance / 180.)
            .min(self.span / 92.)
            .min(1.)
    }
}
