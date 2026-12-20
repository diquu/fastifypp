//! Sleep timer timing and fade curve.

use std::time::{Duration, Instant};

/// Minutes offered by the player bar's sleep timer menu.
pub const PRESETS_MINUTES: [u32; 8] = [5, 10, 15, 30, 45, 60, 90, 120];
/// The range a custom sleep timer may be set to, in minutes.
pub const CUSTOM_MINUTES: std::ops::RangeInclusive<u32> = 1..=1440;

/// A typed custom timer length, from one minute to a whole day. Anything
/// else, including an empty field or digits past the range, is `None`.
pub fn parse_custom_minutes(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let minutes: u32 = text.parse().ok()?;
    CUSTOM_MINUTES.contains(&minutes).then_some(minutes)
}
/// How long the local volume fades out before playback pauses.
pub const FADE: Duration = Duration::from_secs(12);
/// How often the fade advances while it runs.
pub const FADE_STEP: Duration = Duration::from_millis(50);

/// A sleep timer set for a length of time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer {
    deadline: Instant,
    minutes: u32,
}

impl Timer {
    /// A timer that ends `minutes` from `now`.
    pub fn after(now: Instant, minutes: u32) -> Self {
        Self {
            deadline: now + Duration::from_secs(u64::from(minutes) * 60),
            minutes,
        }
    }

    /// The length chosen for this timer, in minutes.
    pub fn minutes(&self) -> u32 {
        self.minutes
    }

    /// When the timer pauses playback.
    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    /// How much time remains at `now`.
    pub fn remaining(&self, now: Instant) -> Duration {
        self.deadline.saturating_duration_since(now)
    }

    /// Whether the timer has reached its deadline at `now`.
    pub fn due(&self, now: Instant) -> bool {
        now >= self.deadline
    }
}

/// How far into the fade window `now` is: `None` before the fade starts,
/// then `0.0` at its start through `1.0` at the deadline.
pub fn fade_progress(now: Instant, timer: &Timer) -> Option<f32> {
    let remaining = timer.remaining(now);
    if remaining > FADE {
        return None;
    }
    Some((1.0 - remaining.as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0))
}

/// The volume multiplier at `progress`, easing from 1 to 0 with a cosine.
pub fn fade_gain(progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    0.5 * (1.0 + (std::f32::consts::PI * progress).cos())
}

/// The faded local volume for `base` at `progress`.
pub fn faded_volume(base: u16, progress: f32) -> u16 {
    if progress >= 1.0 {
        return 0;
    }
    if progress <= 0.0 {
        return base;
    }
    let scaled = f32::from(base) * fade_gain(progress);
    scaled.round().clamp(0.0, f32::from(u16::MAX)) as u16
}

/// The remaining time as `MM:SS`, rounding up partial seconds so the display
/// never reaches `00:00` before the timer does.
pub fn format_remaining(remaining: Duration) -> String {
    let mut seconds = remaining.as_secs();
    if remaining.subsec_nanos() > 0 {
        seconds = seconds.saturating_add(1);
    }
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// How long until the next fade step or the start of the fade.
pub fn next_wake(now: Instant, timer: &Timer) -> Duration {
    let remaining = timer.remaining(now);
    if remaining > FADE {
        remaining - FADE
    } else {
        remaining.min(FADE_STEP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_short_evenings_and_long_nights() {
        assert_eq!(PRESETS_MINUTES, [5, 10, 15, 30, 45, 60, 90, 120]);
        for minutes in PRESETS_MINUTES {
            assert!(CUSTOM_MINUTES.contains(&minutes), "{minutes}");
        }
    }

    #[test]
    fn custom_minutes_are_parsed_only_inside_the_allowed_range() {
        assert_eq!(parse_custom_minutes("1"), Some(1));
        assert_eq!(parse_custom_minutes("45"), Some(45));
        assert_eq!(parse_custom_minutes(" 90 "), Some(90));
        assert_eq!(parse_custom_minutes("015"), Some(15));
        assert_eq!(parse_custom_minutes("1440"), Some(1440));
        assert_eq!(parse_custom_minutes(""), None);
        assert_eq!(parse_custom_minutes("   "), None);
        assert_eq!(parse_custom_minutes("0"), None);
        assert_eq!(parse_custom_minutes("1441"), None);
        assert_eq!(parse_custom_minutes("-5"), None);
        assert_eq!(parse_custom_minutes("+5"), None);
        assert_eq!(parse_custom_minutes("1.5"), None);
        assert_eq!(parse_custom_minutes("12 min"), None);
        assert_eq!(parse_custom_minutes("abc"), None);
        assert_eq!(parse_custom_minutes("99999999999999999999"), None);
    }

    #[test]
    fn a_timer_counts_down_and_becomes_due_at_its_deadline() {
        let start = Instant::now();
        let timer = Timer::after(start, 15);
        assert_eq!(timer.minutes(), 15);
        assert_eq!(timer.deadline(), start + Duration::from_secs(15 * 60));
        assert_eq!(timer.remaining(start), Duration::from_secs(900));
        assert_eq!(
            timer.remaining(timer.deadline() - Duration::from_secs(90)),
            Duration::from_secs(90)
        );
        assert_eq!(timer.remaining(timer.deadline()), Duration::ZERO);
        assert!(!timer.due(timer.deadline() - Duration::from_millis(1)));
        assert!(timer.due(timer.deadline()));
        assert!(timer.due(timer.deadline() + Duration::from_secs(1)));
    }

    #[test]
    fn the_fade_runs_only_through_the_last_twelve_seconds() {
        let start = Instant::now();
        let timer = Timer::after(start, 15);
        assert_eq!(
            fade_progress(timer.deadline() - FADE - Duration::from_millis(1), &timer),
            None
        );
        assert_eq!(fade_progress(timer.deadline() - FADE, &timer), Some(0.0));
        let middle = fade_progress(timer.deadline() - FADE / 2, &timer).unwrap();
        assert!((middle - 0.5).abs() < 0.001, "{middle}");
        assert_eq!(fade_progress(timer.deadline(), &timer), Some(1.0));
    }

    #[test]
    fn the_cosine_fade_curves_gently_from_full_to_silence() {
        assert_eq!(fade_gain(0.0), 1.0);
        assert!((fade_gain(0.5) - 0.5).abs() < 1e-6);
        assert!(fade_gain(1.0).abs() < 1e-6);
        let mut previous = fade_gain(0.0);
        for step in 1..=100 {
            let gain = fade_gain(step as f32 / 100.0);
            assert!(gain <= previous + 1e-6, "step {step}");
            previous = gain;
        }
        assert_eq!(faded_volume(60_000, 0.0), 60_000);
        assert_eq!(faded_volume(60_000, 1.0), 0);
        let middle = faded_volume(60_000, 0.5);
        assert!((29_999..=30_001).contains(&middle), "{middle}");
        assert_eq!(faded_volume(u16::MAX, 0.0), u16::MAX);
        assert_eq!(faded_volume(0, 0.25), 0);
        assert_eq!(faded_volume(u16::MAX, 1.5), 0);
        assert_eq!(faded_volume(u16::MAX, -0.5), u16::MAX);
    }

    #[test]
    fn remaining_time_is_shown_as_ceiling_minutes_and_seconds() {
        assert_eq!(format_remaining(Duration::ZERO), "00:00");
        assert_eq!(format_remaining(Duration::from_millis(1)), "00:01");
        assert_eq!(format_remaining(Duration::from_millis(999)), "00:01");
        assert_eq!(format_remaining(Duration::from_secs(59)), "00:59");
        assert_eq!(format_remaining(Duration::from_millis(59_001)), "01:00");
        assert_eq!(format_remaining(Duration::from_secs(14 * 60 + 32)), "14:32");
        assert_eq!(format_remaining(Duration::from_secs(60 * 60)), "60:00");
    }

    #[test]
    fn the_timer_wakes_at_the_fade_start_and_then_every_fade_step() {
        let start = Instant::now();
        let timer = Timer::after(start, 15);
        assert_eq!(
            next_wake(start, &timer),
            Duration::from_secs(15 * 60) - FADE
        );
        let before_fade = timer.deadline() - FADE - Duration::from_millis(250);
        assert_eq!(next_wake(before_fade, &timer), Duration::from_millis(250));
        let fading = timer.deadline() - FADE / 2;
        assert_eq!(next_wake(fading, &timer), FADE_STEP);
        let almost_due = timer.deadline() - Duration::from_millis(10);
        assert_eq!(next_wake(almost_due, &timer), Duration::from_millis(10));
        assert_eq!(next_wake(timer.deadline(), &timer), Duration::ZERO);
    }
}
