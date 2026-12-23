//! Whether the desktop asks for less motion: Windows' "Animation effects",
//! macOS's "Reduce motion" and GNOME's "Animations". When it does, the
//! interface shows where each animation ends at once: egui's own easing and
//! scrolling to a place, the reveal of a new theme, the fades that follow
//! the song, the lyrics, hover highlights and play buttons, sections opening
//! or closing, and rows making room for a drag.

use std::time::{Duration, Instant};

/// How long an answer is trusted before the system is asked again.
const RECHECK: Duration = Duration::from_secs(1);

/// egui's easing time for hover, expansion and similar state changes.
pub const ANIMATION_TIME: f32 = 0.12;

/// How long a hover highlight takes to come and go. Slow enough to read as
/// a movement, short enough not to lag behind the pointer.
pub const HOVER_TIME: f32 = 0.16;

/// How long a section takes to open or close.
pub const REVEAL_TIME: f32 = 0.22;

/// The system's preference, asked at most once a second.
#[derive(Default)]
pub struct Motion {
    reduced: bool,
    checked: Option<Instant>,
    /// What the Linux desktop portal said at the last check.
    desktop: Option<bool>,
}

impl Motion {
    /// Whether less motion is asked for, as of the last check.
    pub fn reduced(&self) -> bool {
        self.reduced
    }

    /// Asks the system again when the last answer is a second old, and
    /// answers whether the preference changed. `desktop_animations` is what
    /// the Linux desktop portal last said about animations, if anything.
    /// The portal wakes the app when that changes, and nothing asks again
    /// a second later, so a new answer from it applies at once.
    pub fn refresh(&mut self, now: Instant, desktop_animations: Option<bool>) -> bool {
        if desktop_animations == self.desktop
            && self
                .checked
                .is_some_and(|checked| now.duration_since(checked) < RECHECK)
        {
            return false;
        }
        self.checked = Some(now);
        self.desktop = desktop_animations;
        self.set(system_reduced(desktop_animations))
    }

    /// Takes `reduced` as the preference, and answers whether it changed.
    pub fn set(&mut self, reduced: bool) -> bool {
        let changed = self.reduced != reduced;
        self.reduced = reduced;
        changed
    }
}

/// Sets egui's easing and scrolling for `reduced`, none when less motion is
/// asked for, and keeps it for the views' own animations to read.
pub fn apply(ctx: &egui::Context, reduced: bool) {
    let time = if reduced { 0.0 } else { ANIMATION_TIME };
    let scroll = if reduced {
        egui::style::ScrollAnimation::none()
    } else {
        egui::style::ScrollAnimation::default()
    };
    ctx.all_styles_mut(|style| {
        style.animation_time = time;
        style.scroll_animation = scroll;
    });
    ctx.data_mut(|data| data.insert_temp(reduced_id(), reduced));
}

fn reduced_id() -> egui::Id {
    egui::Id::unique("spotifast-reduced-motion")
}

/// Whether less motion is asked for, as last applied to `ctx`.
pub fn reduced(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(reduced_id()))
        .unwrap_or(false)
}

/// How long an animation of `seconds` takes: none when less motion is asked
/// for, so it shows where it ends at once.
pub fn seconds(ctx: &egui::Context, seconds: f32) -> f32 {
    if reduced(ctx) { 0.0 } else { seconds }
}

/// A scroll to a place over `seconds`, or at once when less motion is asked
/// for.
pub fn scroll(ctx: &egui::Context, seconds: f32) -> egui::style::ScrollAnimation {
    if reduced(ctx) {
        egui::style::ScrollAnimation::none()
    } else {
        egui::style::ScrollAnimation::duration(seconds)
    }
}

/// Quick at first, settling at the end: the curve the views' own fades use.
pub fn ease_out(t: f32) -> f32 {
    egui::emath::easing::cubic_out(t)
}

/// From 0 to 1 while `on` (and back while not) over `seconds`, eased out.
/// Call it every frame the thing it drives is on screen, even while `on` is
/// false: egui starts an animation from the value it saw last, and a first
/// call with `on` true lands on the end state at once. Reduced motion does
/// the same on purpose.
pub fn state(ctx: &egui::Context, id: egui::Id, on: bool, seconds: f32) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, self::seconds(ctx, seconds), ease_out)
}

/// [`state`] with [`HOVER_TIME`].
pub fn hover(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    state(ctx, id, on, HOVER_TIME)
}

/// [`state`] with [`REVEAL_TIME`].
pub fn reveal(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    state(ctx, id, on, REVEAL_TIME)
}

/// `from` mixed towards `to` by `t`, in gamma space, as the views blend
/// palette colours.
pub fn mix(from: egui::Color32, to: egui::Color32, t: f32) -> egui::Color32 {
    from.lerp_to_gamma(to, t.clamp(0.0, 1.0))
}

/// `color` at `t` of its alpha, for fades over whatever is beneath.
pub fn fade(color: egui::Color32, t: f32) -> egui::Color32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    egui::Color32::from_rgba_unmultiplied(r, g, b, (f32::from(a) * t.clamp(0.0, 1.0)).round() as u8)
}

/// A damped spring's character: how long it takes to answer (seconds) and
/// how much it resists overshooting (1.0 is critical damping, below that it
/// swings past and back).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub response: f32,
    pub damping: f32,
}

/// A quick move that is already at its end: closing panels, small snaps.
pub const SNAP: Tuning = Tuning {
    response: 0.22,
    damping: 1.0,
};

/// A gentle move with a breath of settle: opening panels, content swaps.
pub const SMOOTH: Tuning = Tuning {
    response: 0.34,
    damping: 0.92,
};

/// A slower, unhurried arrival with no overshoot: lyrics revealing.
pub const SETTLE: Tuning = Tuning {
    response: 0.45,
    damping: 1.0,
};

/// Below this distance and speed a spring is considered arrived and is
/// placed exactly on its target so the frame loop can stop asking for work.
const SPRING_VALUE_EPS: f32 = 0.0005;
const SPRING_SPEED_EPS: f32 = 0.005;
/// Integration step. Damped springs are stiff, so a 60 Hz step is too coarse
/// to stay stable at SNAP's response; substeps keep every tuning exact.
const SPRING_SUBSTEP: f32 = 1.0 / 240.0;
const SPRING_MAX_SUBSTEPS: u32 = 64;

/// A one-dimensional spring chasing a target. Retargeting mid-flight keeps
/// the current value and velocity, so a reversal bends instead of jumping.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
}

impl Spring {
    /// A spring resting on `value`.
    pub fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    /// Points at `target` without disturbing the current motion.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Puts the spring at `value` with no velocity.
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.velocity = 0.0;
        self.target = value;
    }

    /// Places the spring exactly on its target, stopping it.
    pub fn snap_to_target(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
    }

    /// Whether the spring is close enough to its target to be at rest.
    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() <= SPRING_VALUE_EPS
            && self.velocity.abs() <= SPRING_SPEED_EPS
    }

    /// Advances by `dt` seconds under `tuning` and returns the new value.
    /// A settled spring lands exactly on its target.
    pub fn step(&mut self, dt: f32, tuning: Tuning) -> f32 {
        if !dt.is_finite() || dt <= 0.0 {
            return self.value;
        }
        if self.is_settled() {
            self.snap_to_target();
            return self.value;
        }
        let dt = dt.min(0.25);
        let steps = ((dt / SPRING_SUBSTEP).ceil() as u32).clamp(1, SPRING_MAX_SUBSTEPS);
        let h = dt / steps as f32;
        let omega = std::f32::consts::TAU / tuning.response.max(0.016);
        let damping = 2.0 * tuning.damping.max(0.0) * omega;
        for _ in 0..steps {
            let accel = -omega * omega * (self.value - self.target) - damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        if self.is_settled() {
            self.snap_to_target();
        }
        self.value
    }
}

/// Which panel occupies the right dock when it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightPanel {
    Queue,
    Friends,
}

/// The right dock's target this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightTarget {
    None,
    Queue,
    Friends,
}

/// Where the window shell is heading this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellTargets {
    /// The library sidebar is open.
    pub sidebar: bool,
    /// The shared right dock is open and showing this panel.
    pub right: RightTarget,
    /// Full-screen lyrics cover the window.
    pub lyrics: bool,
}

/// Springs behind the window's panel and view transitions. Kept on `App` so
/// a transition interrupted halfway carries its velocity into the reversal.
#[derive(Clone, Copy, Debug)]
pub struct ShellMotion {
    /// Sidebar visibility, 0 closed to 1 open.
    pub sidebar: Spring,
    /// Right dock width fraction, 0 closed to 1 open.
    pub right: Spring,
    /// Right dock contents, 0 queue to 1 friends.
    pub right_content: Spring,
    /// Full-screen lyrics reveal, 0 closed to 1 open.
    pub lyrics: Spring,
    /// Sidebar expanded artwork reveal, 0 hidden to 1 shown.
    pub art: Spring,
    /// The panel the right dock last showed, so a closing dock still has
    /// content to slide out with.
    pub last_right: RightPanel,
    /// Whether the shell has drawn once yet. The first frame takes the state
    /// it finds without animating it in, so launch and tests land whole.
    pub primed: bool,
    /// Same first-frame rule for the sidebar's expanded artwork.
    pub art_primed: bool,
    /// Whether a user action asked the shell to animate. Without one the
    /// springs rest on their targets, so state restored or switched outside
    /// the action queue lands whole instead of playing catch-up.
    pub animating: bool,
}

impl ShellMotion {
    /// Springs placed at the state the app starts in, with no opening
    /// animation for what is already on screen.
    pub fn new(sidebar: bool, right: RightTarget, lyrics: bool, art: bool) -> Self {
        let sidebar = if sidebar { 1.0 } else { 0.0 };
        let right_open = if right == RightTarget::None { 0.0 } else { 1.0 };
        let friends = if right == RightTarget::Friends {
            1.0
        } else {
            0.0
        };
        let lyrics = if lyrics { 1.0 } else { 0.0 };
        let art = if art { 1.0 } else { 0.0 };
        Self {
            sidebar: Spring::new(sidebar),
            right: Spring::new(right_open),
            right_content: Spring::new(friends),
            lyrics: Spring::new(lyrics),
            art: Spring::new(art),
            last_right: if right == RightTarget::Friends {
                RightPanel::Friends
            } else {
                RightPanel::Queue
            },
            primed: false,
            art_primed: false,
            animating: false,
        }
    }

    /// Lets the next frames travel to their targets instead of landing whole.
    pub fn wake(&mut self) {
        self.animating = true;
    }

    /// Places every spring on `targets` with no travel, for the first frame
    /// or any time the shell should land whole.
    pub fn sync(&mut self, targets: ShellTargets) {
        self.sidebar.snap(if targets.sidebar { 1.0 } else { 0.0 });
        self.right.snap(if targets.right == RightTarget::None {
            0.0
        } else {
            1.0
        });
        self.lyrics.snap(if targets.lyrics { 1.0 } else { 0.0 });
        match targets.right {
            RightTarget::Queue => {
                self.last_right = RightPanel::Queue;
                self.right_content.snap(0.0);
            }
            RightTarget::Friends => {
                self.last_right = RightPanel::Friends;
                self.right_content.snap(1.0);
            }
            RightTarget::None => {}
        }
    }

    /// Advances the shell springs toward `targets`. Reduced motion lands every
    /// spring on its target at once. Returns whether anything is still moving
    /// and needs another frame.
    pub fn advance(&mut self, ctx: &egui::Context, targets: ShellTargets, dt: f32) -> bool {
        let reduced = reduced(ctx);
        let sidebar_target = if targets.sidebar { 1.0 } else { 0.0 };
        let right_target = if targets.right == RightTarget::None {
            0.0
        } else {
            1.0
        };
        let lyrics_target = if targets.lyrics { 1.0 } else { 0.0 };

        if reduced {
            self.sidebar.set_target(sidebar_target);
            self.right.set_target(right_target);
            self.lyrics.set_target(lyrics_target);
            match targets.right {
                RightTarget::Queue => {
                    self.last_right = RightPanel::Queue;
                    self.right_content.snap(0.0);
                }
                RightTarget::Friends => {
                    self.last_right = RightPanel::Friends;
                    self.right_content.snap(1.0);
                }
                RightTarget::None => self.right_content.snap_to_target(),
            }
            self.sidebar.snap_to_target();
            self.right.snap_to_target();
            self.lyrics.snap_to_target();
            return false;
        }

        let was_closed = self.right.value() <= 0.001;
        match targets.right {
            RightTarget::Queue => {
                self.last_right = RightPanel::Queue;
                if was_closed {
                    self.right_content.snap(0.0);
                } else {
                    self.right_content.set_target(0.0);
                }
            }
            RightTarget::Friends => {
                self.last_right = RightPanel::Friends;
                if was_closed {
                    self.right_content.snap(1.0);
                } else {
                    self.right_content.set_target(1.0);
                }
            }
            RightTarget::None => {}
        }

        let content_target = self.right_content.target();
        let mut moving = false;
        for (spring, target, opening, closing) in [
            (&mut self.sidebar, sidebar_target, SMOOTH, SNAP),
            (&mut self.right, right_target, SMOOTH, SNAP),
            (&mut self.lyrics, lyrics_target, SETTLE, SNAP),
            (&mut self.right_content, content_target, SMOOTH, SNAP),
        ] {
            spring.set_target(target);
            if spring.value() != target {
                let tuning = if target > spring.value() {
                    opening
                } else {
                    closing
                };
                spring.step(dt, tuning);
            }
            if spring.value() != target {
                moving = true;
            }
        }
        moving
    }
}

#[cfg(windows)]
fn system_reduced(_desktop_animations: Option<bool>) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled: windows_sys::core::BOOL = 1;
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut windows_sys::core::BOOL).cast(),
            0,
        )
    };
    read != 0 && enabled == 0
}

#[cfg(target_os = "macos")]
fn system_reduced(_desktop_animations: Option<bool>) -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_reduced(desktop_animations: Option<bool>) -> bool {
    desktop_animations == Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_asked_at_most_once_a_second() {
        let mut motion = Motion::default();
        let start = Instant::now();
        motion.refresh(start, None);
        motion.set(true);
        assert!(!motion.refresh(start + Duration::from_millis(500), None));
        assert!(motion.reduced(), "a fresh answer is kept");
    }

    #[test]
    fn a_change_is_reported_once() {
        let mut motion = Motion::default();
        assert!(motion.set(true));
        assert!(!motion.set(true));
        assert!(motion.set(false));
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn linux_follows_the_desktops_animations_setting() {
        assert!(system_reduced(Some(false)));
        assert!(!system_reduced(Some(true)));
        assert!(!system_reduced(None));
    }

    /// The portal wakes the app once when its switch changes; that answer
    /// applies then, even within a second of the last check.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn a_portal_change_applies_within_the_second() {
        let mut motion = Motion::default();
        let start = Instant::now();
        assert!(!motion.refresh(start, Some(true)));
        assert!(motion.refresh(start + Duration::from_millis(100), Some(false)));
        assert!(motion.reduced());
        assert!(
            !motion.refresh(start + Duration::from_millis(200), Some(false)),
            "an unchanged answer waits out the second"
        );
        assert!(motion.refresh(start + Duration::from_millis(300), Some(true)));
        assert!(!motion.reduced());
    }

    #[test]
    fn reduced_motion_turns_egui_easing_off() {
        let ctx = egui::Context::default();
        apply(&ctx, true);
        assert_eq!(ctx.global_style().animation_time, 0.0);
        assert_eq!(
            ctx.global_style().scroll_animation,
            egui::style::ScrollAnimation::none()
        );
        apply(&ctx, false);
        assert_eq!(ctx.global_style().animation_time, ANIMATION_TIME);
        assert_eq!(
            ctx.global_style().scroll_animation,
            egui::style::ScrollAnimation::default()
        );
    }

    /// The views' own animations read the same preference: none with less
    /// motion, their own length otherwise.
    #[test]
    fn the_views_own_animations_follow_the_preference() {
        let ctx = egui::Context::default();
        assert_eq!(seconds(&ctx, 0.3), 0.3, "motion until told otherwise");
        apply(&ctx, true);
        assert_eq!(seconds(&ctx, 0.3), 0.0);
        assert_eq!(scroll(&ctx, 0.45), egui::style::ScrollAnimation::none());
        apply(&ctx, false);
        assert_eq!(seconds(&ctx, 0.3), 0.3);
        assert_eq!(
            scroll(&ctx, 0.45),
            egui::style::ScrollAnimation::duration(0.45)
        );
    }

    #[test]
    fn the_easing_curve_starts_and_ends_where_it_should() {
        assert!(ease_out(0.0).abs() < 1e-6);
        assert!((ease_out(1.0) - 1.0).abs() < 1e-6);
        let mut last = 0.0;
        for step in 0..=10 {
            let value = ease_out(step as f32 / 10.0);
            assert!(value >= last, "the curve never goes back");
            last = value;
        }
    }

    /// A reduced-motion transition shows its end state on the first frame,
    /// even though egui would otherwise start it from zero.
    #[test]
    fn transitions_snap_to_their_end_state_with_less_motion() {
        let ctx = egui::Context::default();
        apply(&ctx, true);
        let id = egui::Id::unique("motion-test-transition");
        let mut values = Vec::new();
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
                values.push(state(&ctx, id, true, REVEAL_TIME));
            });
            output.textures_delta.clear();
        }
        assert!(values.iter().all(|value| *value == 1.0), "{values:?}");
    }

    #[test]
    fn fading_a_colour_only_changes_its_alpha() {
        let color = egui::Color32::from_rgb(10, 20, 30);
        assert_eq!(fade(color, 0.0).to_srgba_unmultiplied()[3], 0);
        assert_eq!(fade(color, 0.5).to_srgba_unmultiplied()[3], 128);
        assert_eq!(fade(color, 1.0), color);
        let [r, g, b, _] = fade(color, 0.5).to_srgba_unmultiplied();
        assert_eq!((r, g, b), (10, 20, 30));
    }

    #[test]
    fn a_spring_converges_smoothly_onto_its_target() {
        for tuning in [SNAP, SMOOTH, SETTLE] {
            let mut spring = Spring::new(0.0);
            spring.set_target(1.0);
            let mut last = 0.0;
            let mut overshoot = 0.0_f32;
            let mut frames = 0;
            while !spring.is_settled() && frames < 600 {
                spring.step(1.0 / 60.0, tuning);
                assert!(spring.value().is_finite());
                overshoot = overshoot.max(spring.value() - 1.0);
                last = spring.value();
                frames += 1;
            }
            assert!(spring.is_settled(), "{tuning:?} did not settle");
            assert_eq!(spring.value(), 1.0, "{tuning:?} lands exactly");
            assert_eq!(spring.value(), spring.target());
            assert!(frames < 90, "{tuning:?} took {frames} frames");
            assert!(
                overshoot < 0.02,
                "{tuning:?} overshot by {overshoot} (last {last})"
            );
        }
    }

    #[test]
    fn retargeting_a_spring_keeps_its_motion_and_bends_back() {
        let mut spring = Spring::new(0.0);
        spring.set_target(1.0);
        for _ in 0..6 {
            spring.step(1.0 / 60.0, SMOOTH);
        }
        let moving = spring.value();
        let speed = spring.velocity();
        assert!(moving > 0.1 && moving < 0.9, "mid-flight at {moving}");
        assert!(speed > 0.0);
        spring.set_target(0.0);
        assert_eq!(spring.value(), moving, "value does not jump");
        assert_eq!(
            spring.velocity(),
            speed,
            "velocity carries into the reversal"
        );
        for _ in 0..180 {
            spring.step(1.0 / 60.0, SNAP);
        }
        assert_eq!(spring.value(), 0.0);
    }

    #[test]
    fn a_spring_does_not_move_without_time() {
        let mut spring = Spring::new(0.0);
        spring.set_target(1.0);
        assert_eq!(spring.step(0.0, SNAP), 0.0);
        assert_eq!(spring.step(-1.0, SNAP), 0.0);
        assert!(!spring.is_settled());
    }

    #[test]
    fn shell_motion_snaps_under_reduced_motion_and_animates_without_it() {
        let ctx = egui::Context::default();
        apply(&ctx, false);
        let mut shell = ShellMotion::new(false, RightTarget::None, false, false);
        let targets = ShellTargets {
            sidebar: true,
            right: RightTarget::Queue,
            lyrics: false,
        };
        assert!(shell.advance(&ctx, targets, 1.0 / 60.0));
        assert!(shell.sidebar.value() > 0.0 && shell.sidebar.value() < 1.0);
        assert!(shell.right.value() > 0.0 && shell.right.value() < 1.0);
        for _ in 0..240 {
            if !shell.advance(&ctx, targets, 1.0 / 60.0) {
                break;
            }
        }
        assert_eq!(shell.sidebar.value(), 1.0);
        assert_eq!(shell.right.value(), 1.0);
        assert_eq!(shell.last_right, RightPanel::Queue);

        apply(&ctx, true);
        let mut snapped = ShellMotion::new(true, RightTarget::Queue, true, false);
        let moving = snapped.advance(
            &ctx,
            ShellTargets {
                sidebar: false,
                right: RightTarget::Friends,
                lyrics: false,
            },
            1.0 / 60.0,
        );
        assert!(!moving);
        assert_eq!(snapped.sidebar.value(), 0.0);
        assert_eq!(snapped.right.value(), 1.0);
        assert_eq!(snapped.lyrics.value(), 0.0);
        assert_eq!(snapped.right_content.value(), 1.0);
        assert_eq!(snapped.last_right, RightPanel::Friends);
    }
}
