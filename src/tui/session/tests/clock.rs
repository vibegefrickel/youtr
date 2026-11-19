//! The draw decision of the minute clock.

use super::*;

/// The time `seconds` after a full minute of the wall clock.
fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 / 60 * 60 + seconds)
}

#[test]
fn a_quiet_screen_keeps_its_minute() {
    let clock = MinuteClock::drawn_at(at(20));
    assert!(!needs_draw(false, &clock, at(50)));
}

#[test]
fn a_change_draws_at_once() {
    let clock = MinuteClock::drawn_at(at(20));
    assert!(needs_draw(true, &clock, at(21)));
}

#[test]
fn the_next_minute_draws_also_after_a_sleep() {
    let clock = MinuteClock::drawn_at(at(20));
    assert!(needs_draw(false, &clock, at(60)));
    assert!(needs_draw(false, &clock, at(3600)));
}

#[test]
fn a_wall_clock_that_goes_back_draws() {
    let clock = MinuteClock::drawn_at(at(3600));
    assert!(needs_draw(false, &clock, at(20)));
}
