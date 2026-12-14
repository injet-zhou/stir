use super::*;

fn run(e: &mut Engine, n: u64, idle: bool) -> Vec<Change> {
    let mut updates = Vec::new();
    for _ in 0..n {
        let s = Sample {
            now: e.last.unwrap_or(0) + SECOND,
            idle: if idle { e.idle + SECOND } else { 0 },
            foreground: 1,
            ..Sample::default()
        };
        let c = e.tick(Rhythm::default(), s);
        if c.completed.is_some() {
            updates.push(c)
        }
    }
    updates
}
fn work(n: u64) -> Engine {
    let mut e = Engine::default();
    run(&mut e, n + 1, false);
    e
}
#[test]
fn short_idle_resets_one_clock_and_continuation_upgrades_once() {
    let mut e = work(1201);
    assert_eq!(e.due, Some(Kind::Micro));
    assert!(run(&mut e, 29, true).is_empty());
    assert_eq!(run(&mut e, 1, true)[0].completed, Some(Kind::Micro));
    assert_eq!(e.micro, 0);
    assert_eq!(e.rest, 20 * MINUTE + SECOND);
    let changes = run(&mut e, 1000, true);
    assert_eq!(
        changes,
        vec![Change {
            completed: Some(Kind::Rest),
            upgrade: true,
            ..Change::default()
        }]
    );
    assert_eq!((e.micro, e.rest), (0, 0));
}
#[test]
fn rest_has_priority_and_cannot_be_paid_with_a_micro() {
    let mut e = work(3600);
    assert_eq!(e.due, Some(Kind::Rest));
    assert!(run(&mut e, 60, true).is_empty());
    assert_eq!(e.due, Some(Kind::Rest));
    run(&mut e, 240, true);
    assert_eq!(e.due, None);
}
#[test]
fn media_is_not_retroactive_idle() {
    let mut e = work(1300);
    let mut s = Sample {
        now: e.last.unwrap(),
        engaged: true,
        idle: 2_000_000,
        ..Sample::default()
    };
    for _ in 0..35 {
        s.now += 1000;
        e.tick(Rhythm::default(), s);
    }
    s.engaged = false;
    s.now += 1000;
    e.tick(Rhythm::default(), s);
    assert_eq!(e.idle, 1000);
    assert_eq!(e.due, Some(Kind::Micro));
}
#[test]
fn snooze_is_exact_and_does_not_erase_work() {
    let mut e = work(1300);
    let now = e.last.unwrap();
    assert!(e.postpone(now));
    assert!(!e.postpone(now + 100));
    run(&mut e, 179, false);
    assert_eq!(e.fog(now + 179_999), 0.);
    run(&mut e, 2, false);
    assert!(e.fog(now + 181_000) > 0.);
    assert_eq!(e.micro, 1481 * SECOND);
}
#[test]
fn defer_until_settled_and_suppress_immediately() {
    let mut e = work(1300);
    let mut s = Sample {
        now: e.last.unwrap(),
        foreground: 2,
        ..Sample::default()
    };
    for (ms, fg, visible) in [
        (100, 2, false),
        (200, 1, false),
        (200, 2, false),
        (599, 2, false),
        (1, 2, true),
    ] {
        s.now += ms;
        s.foreground = fg;
        e.tick(Rhythm::default(), s);
        assert_eq!(e.bar_age(s.now).is_some(), visible);
    }
    s.quiet = true;
    s.now += 100;
    e.tick(Rhythm::default(), s);
    assert!(e.bar_age(s.now).is_none());
    assert_eq!(e.fog(s.now), 0.);
    s.quiet = false;
    s.now += 1000;
    e.tick(Rhythm::default(), s);
    assert_eq!(e.fog(s.now), 0.);
}
#[test]
fn paused_time_and_sleep_are_not_work() {
    let mut e = work(2400);
    e.paused = true;
    run(&mut e, 1000, false);
    assert_eq!(e.micro, 2400 * SECOND);
    e.paused = false;
    // The Windows adapter now supplies an observed suspend duration as idle,
    // even if the user woke the computer with the keyboard.
    let c = e.tick(
        Rhythm::default(),
        Sample {
            now: e.last.unwrap() + 60 * MINUTE,
            idle: 60 * MINUTE,
            ..Sample::default()
        },
    );
    assert!(!c.upgrade);
    assert_eq!(c.active, 0);
    assert_eq!(c.completed, Some(Kind::Rest));
    assert_eq!(e.rest, 0);
}
#[test]
fn no_click_or_jitter_can_snooze() {
    let mut g = Wipe::new(0, (0., 0.));
    for i in 0..1000 {
        assert!(g.step(i * 5, ((i % 8) as f32, 0.)) < 1.);
    }
    let mut g = Wipe::new(0, (0., 0.));
    for i in 1..=10 {
        assert!(g.step(20 * i, (0., i as f32 * 20.)) < 1.);
    }
    assert_eq!(g.step(960, (0., 200.)), 1.);
}
#[test]
fn transient_switcher_does_not_swallow_breakpoint() {
    let mut e = work(1280);
    let mut s = Sample {
        now: e.last.unwrap(),
        ..Sample::default()
    };
    for window in [0, 7, 7] {
        s.foreground = window;
        s.now += 700;
        e.tick(Rhythm::default(), s);
    }
    assert!(e.bar_age(s.now).is_some());
    run(&mut e, 15, false);
    assert!(e.bar_age(e.last.unwrap()).is_none());
}

#[test]
fn escalation_preserves_fog_and_long_idle_cancels_delay() {
    let mut e = work(3599);
    let strength = e.fog(e.last.unwrap());
    run(&mut e, 1, false);
    assert_eq!(e.due, Some(Kind::Rest));
    assert!(e.fog(e.last.unwrap()) >= strength && strength > 0.7);
    let r = Rhythm {
        long_idle: 2 * MINUTE,
        ..Rhythm::default()
    };
    assert!(e.postpone(e.last.unwrap()));
    for i in 1..=120 {
        e.tick(
            r,
            Sample {
                now: e.last.unwrap() + SECOND,
                idle: i * SECOND,
                ..Sample::default()
            },
        );
    }
    assert_eq!(e.due, None);
    assert_eq!(e.snooze_left(e.last.unwrap()), 0);
}

#[test]
fn short_break_does_not_reset_long_rhythm() {
    let mut e = work(1200);
    run(&mut e, 60, true);
    run(&mut e, 1200, false);
    run(&mut e, 60, true);
    run(&mut e, 1200, false);
    assert_eq!(e.due, Some(Kind::Rest));
    assert_eq!(e.micro, 20 * MINUTE);
    assert_eq!(e.rest, 60 * MINUTE);
}

#[test]
fn reproduce_reading_before_the_first_reminder() {
    let mut e = work(210);
    let r = Rhythm::default();
    assert_eq!(r.micro - e.micro, 16 * MINUTE + 30 * SECOND);
    run(&mut e, 310, false);
    let events = run(&mut e, 45, true);
    run(&mut e, 20, false);
    assert!(events.is_empty());
    assert_eq!(r.micro - e.micro, 10 * MINUTE + 15 * SECOND);
    assert_eq!(r.rest - e.rest, 50 * MINUTE + 15 * SECOND);
    assert_eq!((r.rest - e.rest).div_ceil(MINUTE), 51);
}

#[test]
fn a_delayed_poll_with_fresh_input_is_not_a_break() {
    let mut e = work(520);
    let start = e.last.unwrap();
    let c = e.tick(
        Rhythm::default(),
        Sample {
            now: start + 45 * SECOND,
            idle: 100,
            ..Sample::default()
        },
    );
    assert_eq!(c.completed, None);
    assert_eq!(e.micro, e.rest);
    assert_eq!(e.micro, 565 * SECOND);
}

#[test]
fn idle_that_spans_the_deadline_needs_a_full_post_due_break() {
    let mut e = work(18 * 60);
    assert!(run(&mut e, 119, true).is_empty());
    assert!(!e.is_resting());
    assert_eq!(e.micro, 20 * MINUTE - SECOND);
    assert!(run(&mut e, 1, true).is_empty());
    assert_eq!(e.due, Some(Kind::Micro));
    assert!(run(&mut e, 29, true).is_empty());
    let updates = run(&mut e, 1, true);
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].completed, Some(Kind::Micro));
    assert_eq!(updates[0].reclassify_idle, 29 * SECOND);
    assert_eq!(e.rest, 20 * MINUTE);
    assert!(e.is_resting());
    let upgrades = run(&mut e, 150, true);
    assert_eq!(upgrades.len(), 1);
    assert_eq!(upgrades[0].completed, Some(Kind::Rest));
    assert!(upgrades[0].upgrade);
    assert_eq!(upgrades[0].reclassify_idle, 2 * MINUTE);
    assert_eq!((e.micro, e.rest), (0, 0));
}

#[test]
fn five_minutes_before_the_first_reminder_resets_both_once() {
    let mut e = work(300);
    assert!(run(&mut e, 299, true).is_empty());
    assert_eq!(e.micro, 599 * SECOND);
    let events = run(&mut e, 21, true);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].completed, Some(Kind::Rest));
    assert!(!events[0].upgrade);
    assert_eq!(events[0].reclassify_idle, 299 * SECOND);
    assert!(e.is_resting());
    assert_eq!((e.micro, e.rest), (0, 0));
    run(&mut e, 1, false);
    assert!(!e.is_resting());
    assert_eq!((e.micro, e.rest), (SECOND, SECOND));
}

#[test]
fn input_after_deadline_interrupts_the_required_thirty_seconds() {
    let mut e = work(1195);
    assert!(run(&mut e, 32, true).is_empty());
    run(&mut e, 1, false);
    assert!(run(&mut e, 29, true).is_empty());
    assert_eq!(e.due, Some(Kind::Micro));
    assert_eq!(run(&mut e, 1, true).len(), 1);
    assert_eq!(e.rest, 1228 * SECOND);
}
