//! System-wide shortcuts that control playback while fastify++ is in the
//! background.
//!
//! Shortcuts default to Ctrl+Alt (Ctrl+Option on macOS) so the arrow cluster,
//! Space and a few letters cover playback, volume, seeking and saving with one
//! hand. The person can change each shortcut from Settings, and `prefs.json`
//! remembers the changes. Turning the whole set off leaves the bindings alone.
//!
//! Events arrive on the UI thread through the same control queue as the
//! command-line client and media keys, so nothing here touches playback state
//! directly.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::backend::Waker;
use crate::i18n::{Locale, gettext};
use crate::single_instance::ControlCommand;

/// The modifier every default global shortcut carries.
pub const MODIFIERS: Modifiers = Modifiers::CONTROL.union(Modifiers::ALT);

/// Modifiers a global shortcut may carry.
const ALLOWED_MODIFIERS: Modifiers = Modifiers::CONTROL
    .union(Modifiers::ALT)
    .union(Modifiers::SHIFT)
    .union(Modifiers::META);

/// Modifiers that keep a single-key shortcut from stealing ordinary typing.
const REQUIRED_MODIFIERS: Modifiers = Modifiers::CONTROL
    .union(Modifiers::ALT)
    .union(Modifiers::META);

/// One thing a global shortcut asks fastify++ to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalAction {
    PlayPause,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Mute,
    Like,
    Shuffle,
    Repeat,
    SeekForward,
    SeekBackward,
    Show,
}

impl GlobalAction {
    /// Every shortcut, in the order the Keyboard shortcuts dialog lists them.
    pub const ALL: [Self; 12] = [
        Self::PlayPause,
        Self::Next,
        Self::Previous,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Mute,
        Self::Like,
        Self::Shuffle,
        Self::Repeat,
        Self::SeekForward,
        Self::SeekBackward,
        Self::Show,
    ];

    /// The stable key this action's custom binding is saved under.
    pub fn id(self) -> &'static str {
        match self {
            Self::PlayPause => "play_pause",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::VolumeUp => "volume_up",
            Self::VolumeDown => "volume_down",
            Self::Mute => "mute",
            Self::Like => "like",
            Self::Shuffle => "shuffle",
            Self::Repeat => "repeat",
            Self::SeekForward => "seek_forward",
            Self::SeekBackward => "seek_backward",
            Self::Show => "show",
        }
    }

    /// Whether holding the shortcut repeats. Volume and seeking do.
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Self::VolumeUp | Self::VolumeDown | Self::SeekForward | Self::SeekBackward
        )
    }

    /// The default key and modifiers.
    pub fn default_hotkey(self) -> HotKey {
        let key = match self {
            Self::PlayPause => Code::Space,
            Self::Next => Code::ArrowRight,
            Self::Previous => Code::ArrowLeft,
            Self::VolumeUp => Code::ArrowUp,
            Self::VolumeDown => Code::ArrowDown,
            Self::Mute => Code::KeyM,
            Self::Like => Code::KeyL,
            Self::Shuffle => Code::KeyS,
            Self::Repeat => Code::KeyR,
            Self::SeekForward => Code::ArrowRight,
            Self::SeekBackward => Code::ArrowLeft,
            Self::Show => Code::KeyF,
        };
        let mods = if matches!(self, Self::SeekForward | Self::SeekBackward) {
            MODIFIERS.union(Modifiers::SHIFT)
        } else {
            MODIFIERS
        };
        HotKey::new_with_repeat(Some(mods), key, self.repeats())
    }

    /// The default hotkey, kept as the shorter name callers used before
    /// bindings became customizable.
    pub fn hotkey(self) -> HotKey {
        self.default_hotkey()
    }

    /// What the shortcut sends to the app.
    pub fn command(self) -> ControlCommand {
        match self {
            Self::PlayPause => ControlCommand::PlayPause,
            Self::Next => ControlCommand::Next,
            Self::Previous => ControlCommand::Previous,
            Self::VolumeUp => ControlCommand::VolumeBy(5),
            Self::VolumeDown => ControlCommand::VolumeBy(-5),
            Self::Mute => ControlCommand::ToggleMute,
            Self::Like => ControlCommand::ToggleSaved,
            Self::Shuffle => ControlCommand::ToggleShuffle,
            Self::Repeat => ControlCommand::CycleRepeat,
            Self::SeekForward => ControlCommand::SeekBy(10_000),
            Self::SeekBackward => ControlCommand::SeekBy(-10_000),
            Self::Show => ControlCommand::Show,
        }
    }

    /// The default keys as the keyboard prints them.
    pub fn keys(self) -> String {
        binding_keys(self.default_hotkey())
    }

    /// What the shortcut does, translated.
    pub fn label(self, locale: Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::PlayPause => gettext(locale, "Play or pause"),
            Self::Next => gettext(locale, "Next song"),
            Self::Previous => gettext(locale, "Previous song"),
            Self::VolumeUp => gettext(locale, "Volume up"),
            Self::VolumeDown => gettext(locale, "Volume down"),
            Self::Mute => gettext(locale, "Mute or unmute"),
            Self::Like => gettext(locale, "Like or unlike the playing song"),
            Self::Shuffle => gettext(locale, "Toggle shuffle"),
            Self::Repeat => gettext(locale, "Cycle repeat"),
            Self::SeekForward => gettext(locale, "Seek forward 10 seconds"),
            Self::SeekBackward => gettext(locale, "Seek back 10 seconds"),
            Self::Show => gettext(locale, "Show fastify++"),
        }
    }
}

/// The stored form of a shortcut, such as `control+alt+KeyP`. It parses back
/// with [`HotKey`]'s own parser and never carries a repeat flag or id.
pub fn binding_text(hotkey: HotKey) -> String {
    let mut text = String::new();
    if hotkey.mods.contains(Modifiers::SHIFT) {
        text.push_str("shift+");
    }
    if hotkey.mods.contains(Modifiers::CONTROL) {
        text.push_str("control+");
    }
    if hotkey.mods.contains(Modifiers::ALT) {
        text.push_str("alt+");
    }
    if hotkey.mods.contains(Modifiers::META) {
        text.push_str("meta+");
    }
    text.push_str(&format!("{:?}", hotkey.key));
    text
}

/// Parses a stored shortcut, accepting only combinations that carry Ctrl,
/// Alt or Cmd so a global shortcut never captures plain typing.
pub fn parse_binding(text: &str) -> Option<HotKey> {
    let parsed: HotKey = text.trim().parse().ok()?;
    let mods = parsed.mods & ALLOWED_MODIFIERS;
    if !mods.intersects(REQUIRED_MODIFIERS) {
        return None;
    }
    Some(HotKey::new(Some(mods), parsed.key))
}

/// The shortcut an action currently uses, falling back to its default when
/// `bindings` has no usable override for it.
pub fn binding_for(action: GlobalAction, bindings: &BTreeMap<String, String>) -> HotKey {
    let Some(parsed) = bindings
        .get(action.id())
        .and_then(|text| parse_binding(text))
    else {
        return action.default_hotkey();
    };
    HotKey::new_with_repeat(Some(parsed.mods), parsed.key, action.repeats())
}

/// Drops unknown action ids, malformed shortcuts, plain-key shortcuts and
/// overrides that collide with another action's shortcut, and stores the rest
/// in canonical form. Overrides equal to the default are dropped too.
pub fn sanitize_bindings(bindings: BTreeMap<String, String>) -> BTreeMap<String, String> {
    if bindings.is_empty() {
        return BTreeMap::new();
    }
    let actions: BTreeMap<&str, (usize, GlobalAction)> = GlobalAction::ALL
        .into_iter()
        .enumerate()
        .map(|(index, action)| (action.id(), (index, action)))
        .collect();
    let mut resolved: Vec<HotKey> = GlobalAction::ALL
        .into_iter()
        .map(GlobalAction::default_hotkey)
        .collect();
    let mut clean = BTreeMap::new();
    // Walk the stored overrides in id order so conflicts between two of them
    // resolve the same way on every load.
    for (id, raw) in &bindings {
        let Some(&(index, action)) = actions.get(id.as_str()) else {
            continue;
        };
        let Some(parsed) = parse_binding(raw) else {
            continue;
        };
        let candidate = HotKey::new_with_repeat(Some(parsed.mods), parsed.key, action.repeats());
        if candidate.id() == action.default_hotkey().id() {
            continue;
        }
        let taken = resolved
            .iter()
            .enumerate()
            .any(|(other_index, hotkey)| other_index != index && hotkey.id() == candidate.id());
        if taken {
            continue;
        }
        resolved[index] = candidate;
        clean.insert(action.id().to_string(), binding_text(candidate));
    }
    clean
}

/// The action already using `candidate`, if another one does.
pub fn conflict(
    action: GlobalAction,
    candidate: HotKey,
    bindings: &BTreeMap<String, String>,
) -> Option<GlobalAction> {
    GlobalAction::ALL
        .into_iter()
        .find(|other| *other != action && binding_for(*other, bindings).id() == candidate.id())
}

/// How a shortcut reads to the person. Modifier and key names stay
/// untranslated, as they are printed on the keyboard.
pub fn binding_keys(hotkey: HotKey) -> String {
    let mut parts = Vec::new();
    if hotkey.mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl".to_string());
    }
    if hotkey.mods.contains(Modifiers::ALT) {
        parts.push(if cfg!(target_os = "macos") {
            "Option".to_string()
        } else {
            "Alt".to_string()
        });
    }
    if hotkey.mods.contains(Modifiers::SHIFT) {
        parts.push("Shift".to_string());
    }
    if hotkey.mods.contains(Modifiers::META) {
        parts.push(if cfg!(target_os = "macos") {
            "Cmd".to_string()
        } else {
            "Meta".to_string()
        });
    }
    parts.push(key_label(hotkey.key));
    parts.join("+")
}

fn key_label(code: Code) -> String {
    let raw = format!("{code:?}");
    if let Some(letter) = raw.strip_prefix("Key") {
        return letter.to_string();
    }
    if let Some(digit) = raw.strip_prefix("Digit") {
        return digit.to_string();
    }
    match code {
        Code::ArrowUp => "↑".into(),
        Code::ArrowDown => "↓".into(),
        Code::ArrowLeft => "←".into(),
        Code::ArrowRight => "→".into(),
        Code::Space => "Space".into(),
        Code::Enter => "Enter".into(),
        Code::Tab => "Tab".into(),
        Code::Backspace => "Backspace".into(),
        Code::Delete => "Delete".into(),
        Code::Insert => "Insert".into(),
        Code::Home => "Home".into(),
        Code::End => "End".into(),
        Code::PageUp => "PageUp".into(),
        Code::PageDown => "PageDown".into(),
        Code::Escape => "Esc".into(),
        Code::Comma => ",".into(),
        Code::Period => ".".into(),
        Code::Slash => "/".into(),
        Code::Backslash => "\\".into(),
        Code::Minus => "-".into(),
        Code::Equal => "=".into(),
        Code::Semicolon => ";".into(),
        Code::Quote => "'".into(),
        Code::BracketLeft => "[".into(),
        Code::BracketRight => "]".into(),
        Code::Backquote => "`".into(),
        _ => raw,
    }
}

/// Maps an egui key to the system hotkey code it stands for.
pub fn code_from_egui(key: egui::Key) -> Option<Code> {
    use egui::Key;
    Some(match key {
        Key::ArrowDown => Code::ArrowDown,
        Key::ArrowLeft => Code::ArrowLeft,
        Key::ArrowRight => Code::ArrowRight,
        Key::ArrowUp => Code::ArrowUp,
        Key::Escape => Code::Escape,
        Key::Tab => Code::Tab,
        Key::Backspace => Code::Backspace,
        Key::Enter => Code::Enter,
        Key::Space => Code::Space,
        Key::Insert => Code::Insert,
        Key::Delete => Code::Delete,
        Key::Home => Code::Home,
        Key::End => Code::End,
        Key::PageUp => Code::PageUp,
        Key::PageDown => Code::PageDown,
        Key::Comma => Code::Comma,
        Key::Colon => Code::Semicolon,
        Key::Backslash => Code::Backslash,
        Key::Slash => Code::Slash,
        Key::Pipe => Code::Backslash,
        Key::Questionmark => Code::Slash,
        Key::Exclamationmark => Code::Digit1,
        Key::OpenBracket => Code::BracketLeft,
        Key::CloseBracket => Code::BracketRight,
        Key::OpenCurlyBracket => Code::BracketLeft,
        Key::CloseCurlyBracket => Code::BracketRight,
        Key::Backtick => Code::Backquote,
        Key::Minus => Code::Minus,
        Key::Period => Code::Period,
        Key::Plus => Code::Equal,
        Key::Equals => Code::Equal,
        Key::Semicolon => Code::Semicolon,
        Key::Quote => Code::Quote,
        Key::Num0 => Code::Digit0,
        Key::Num1 => Code::Digit1,
        Key::Num2 => Code::Digit2,
        Key::Num3 => Code::Digit3,
        Key::Num4 => Code::Digit4,
        Key::Num5 => Code::Digit5,
        Key::Num6 => Code::Digit6,
        Key::Num7 => Code::Digit7,
        Key::Num8 => Code::Digit8,
        Key::Num9 => Code::Digit9,
        Key::A => Code::KeyA,
        Key::B => Code::KeyB,
        Key::C => Code::KeyC,
        Key::D => Code::KeyD,
        Key::E => Code::KeyE,
        Key::F => Code::KeyF,
        Key::G => Code::KeyG,
        Key::H => Code::KeyH,
        Key::I => Code::KeyI,
        Key::J => Code::KeyJ,
        Key::K => Code::KeyK,
        Key::L => Code::KeyL,
        Key::M => Code::KeyM,
        Key::N => Code::KeyN,
        Key::O => Code::KeyO,
        Key::P => Code::KeyP,
        Key::Q => Code::KeyQ,
        Key::R => Code::KeyR,
        Key::S => Code::KeyS,
        Key::T => Code::KeyT,
        Key::U => Code::KeyU,
        Key::V => Code::KeyV,
        Key::W => Code::KeyW,
        Key::X => Code::KeyX,
        Key::Y => Code::KeyY,
        Key::Z => Code::KeyZ,
        Key::F1 => Code::F1,
        Key::F2 => Code::F2,
        Key::F3 => Code::F3,
        Key::F4 => Code::F4,
        Key::F5 => Code::F5,
        Key::F6 => Code::F6,
        Key::F7 => Code::F7,
        Key::F8 => Code::F8,
        Key::F9 => Code::F9,
        Key::F10 => Code::F10,
        Key::F11 => Code::F11,
        Key::F12 => Code::F12,
        Key::F13 => Code::F13,
        Key::F14 => Code::F14,
        Key::F15 => Code::F15,
        Key::F16 => Code::F16,
        Key::F17 => Code::F17,
        Key::F18 => Code::F18,
        Key::F19 => Code::F19,
        Key::F20 => Code::F20,
        Key::F21 => Code::F21,
        Key::F22 => Code::F22,
        Key::F23 => Code::F23,
        Key::F24 => Code::F24,
        Key::F25 => Code::F25,
        Key::F26 => Code::F26,
        Key::F27 => Code::F27,
        Key::F28 => Code::F28,
        Key::F29 => Code::F29,
        Key::F30 => Code::F30,
        Key::F31 => Code::F31,
        Key::F32 => Code::F32,
        Key::F33 => Code::F33,
        Key::F34 => Code::F34,
        Key::F35 => Code::F35,
        _ => return None,
    })
}

/// Turns an egui modifier state into system hotkey modifiers. Command on
/// macOS becomes Meta; Ctrl, Alt and Shift keep their own keys everywhere.
pub fn modifiers_from_egui(modifiers: egui::Modifiers) -> Modifiers {
    let mut mods = Modifiers::empty();
    if modifiers.ctrl {
        mods |= Modifiers::CONTROL;
    }
    if modifiers.alt {
        mods |= Modifiers::ALT;
    }
    if modifiers.shift {
        mods |= Modifiers::SHIFT;
    }
    if modifiers.mac_cmd {
        mods |= Modifiers::META;
    }
    mods
}

/// The rows of the global shortcuts section in the Keyboard shortcuts dialog.
pub fn rows(
    locale: Locale,
    bindings: &BTreeMap<String, String>,
) -> Vec<(
    std::borrow::Cow<'static, str>,
    std::borrow::Cow<'static, str>,
)> {
    GlobalAction::ALL
        .into_iter()
        .map(|action| {
            (
                binding_keys(binding_for(action, bindings)).into(),
                action.label(locale),
            )
        })
        .collect()
}

/// The action for a registered hotkey's id when only the defaults exist.
pub fn action_for_id(id: u32) -> Option<GlobalAction> {
    GlobalAction::ALL
        .into_iter()
        .find(|action| action.default_hotkey().id() == id)
}

/// The id-to-action table for a set of bindings.
pub fn dispatch_table(bindings: &BTreeMap<String, String>) -> HashMap<u32, GlobalAction> {
    GlobalAction::ALL
        .into_iter()
        .map(|action| (binding_for(action, bindings).id(), action))
        .collect()
}

/// Queues the command for a hotkey event. Returns whether the id was ours.
pub fn dispatch(
    id: u32,
    queue: &Mutex<Vec<ControlCommand>>,
    table: &HashMap<u32, GlobalAction>,
) -> bool {
    let Some(action) = table.get(&id).copied() else {
        return false;
    };
    queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(action.command());
    true
}

/// Whether this session can register system-wide shortcuts. On Linux the
/// crate grabs keys on X11; Wayland compositors do not expose that, and a
/// grab through XWayland would miss native windows.
pub fn supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("DISPLAY").is_some()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
            && !matches!(std::env::var("XDG_SESSION_TYPE").as_deref(), Ok("wayland"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

static LISTENER_STARTED: AtomicBool = AtomicBool::new(false);

type Dispatch = Arc<Mutex<HashMap<u32, GlobalAction>>>;

fn spawn_listener(queue: Arc<Mutex<Vec<ControlCommand>>>, waker: Waker, table: Dispatch) {
    if LISTENER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let receiver = GlobalHotKeyEvent::receiver().clone();
    let spawned = std::thread::Builder::new()
        .name("global-hotkeys".into())
        .spawn(move || {
            while let Ok(event) = receiver.recv() {
                if event.state() != HotKeyState::Pressed {
                    continue;
                }
                let action = table
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .get(&event.id())
                    .copied();
                let Some(action) = action else {
                    continue;
                };
                queue
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(action.command());
                waker.wake();
            }
        });
    if let Err(error) = spawned {
        LISTENER_STARTED.store(false, Ordering::SeqCst);
        log::warn!("unable to start the global shortcut listener: {error}");
    }
}

/// The app's registration of the system-wide shortcuts.
#[derive(Default)]
pub struct GlobalHotkeys {
    /// Where hotkey events go, shared with the control channel.
    queue: Option<Arc<Mutex<Vec<ControlCommand>>>>,
    /// Whether the person wants the shortcuts; synced to `prefs.json`.
    wanted: bool,
    /// Custom shortcuts by action id; kept in sync with `prefs.json`.
    bindings: BTreeMap<String, String>,
    /// The action whose new shortcut is being captured, if any.
    capturing: Option<GlobalAction>,
    /// Why the last captured shortcut was refused.
    capture_error: Option<String>,
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    failed: Vec<GlobalAction>,
    error: Option<String>,
    dispatch: Dispatch,
}

impl GlobalHotkeys {
    /// Wires the listener to the control queue. Called once by the real app
    /// on the UI thread; tests and the demo never start it.
    pub fn start(&mut self, queue: Arc<Mutex<Vec<ControlCommand>>>, waker: Waker) {
        self.queue = Some(queue.clone());
        spawn_listener(queue, waker, Arc::clone(&self.dispatch));
        self.apply();
    }

    /// Turns the shortcuts on or off. Before [`Self::start`] only remembers
    /// the choice, so demo and tests never touch the operating system.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.wanted == enabled && (self.manager.is_some() || !enabled || self.queue.is_none()) {
            return;
        }
        self.wanted = enabled;
        if self.queue.is_some() {
            self.apply();
        }
    }

    /// Replaces the custom bindings and registers them when running.
    pub fn set_bindings(&mut self, bindings: BTreeMap<String, String>) {
        self.bindings = bindings;
        self.capturing = None;
        self.capture_error = None;
        if self.queue.is_some() {
            self.apply();
        }
    }

    /// Starts listening for a new shortcut for `action`, releasing the
    /// registered shortcuts first so the operating system hands the keys over.
    pub fn start_capture(&mut self, action: GlobalAction) {
        self.capturing = Some(action);
        self.capture_error = None;
        self.release();
        self.failed.clear();
        self.error = None;
    }

    /// Stops capturing and registers the shortcuts again.
    pub fn cancel_capture(&mut self) {
        if self.capturing.take().is_some() {
            self.capture_error = None;
            if self.queue.is_some() {
                self.apply();
            }
        }
    }

    /// The action waiting for a key combination, if any.
    pub fn capturing(&self) -> Option<GlobalAction> {
        self.capturing
    }

    /// Why the last captured shortcut was refused.
    pub fn capture_error(&self) -> Option<&str> {
        self.capture_error.as_deref()
    }

    /// Shows why a captured key combination cannot be used.
    pub fn set_capture_error(&mut self, message: String) {
        self.capture_error = Some(message);
    }

    /// The shortcuts another app already owns, if any.
    pub fn failed(&self) -> &[GlobalAction] {
        &self.failed
    }

    /// Why the manager could not be created, if it failed.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn release(&mut self) {
        self.dispatch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        if let Some(manager) = &self.manager {
            for key in self.registered.drain(..) {
                if let Err(error) = manager.unregister(key) {
                    log::debug!("unable to release a global shortcut: {error}");
                }
            }
        }
        self.registered.clear();
    }

    fn apply(&mut self) {
        self.release();
        self.failed.clear();
        self.error = None;
        if !self.wanted || !supported() || self.capturing.is_some() {
            return;
        }
        if self.manager.is_none() {
            match GlobalHotKeyManager::new() {
                Ok(manager) => self.manager = Some(manager),
                Err(error) => {
                    log::warn!("unable to start global shortcuts: {error}");
                    self.error = Some(error.to_string());
                    return;
                }
            }
        }
        let Some(manager) = &self.manager else {
            return;
        };
        for action in GlobalAction::ALL {
            let key = binding_for(action, &self.bindings);
            match manager.register(key) {
                Ok(()) => {
                    self.registered.push(key);
                    self.dispatch
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .insert(key.id(), action);
                }
                Err(error) => {
                    log::warn!(
                        "global shortcut {} is unavailable: {error}",
                        binding_keys(key)
                    );
                    self.failed.push(action);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_global_action_has_a_unique_binding_and_command() {
        let mut ids = std::collections::BTreeSet::new();
        let mut combos = std::collections::BTreeSet::new();
        let table = dispatch_table(&BTreeMap::new());
        for action in GlobalAction::ALL {
            let hotkey = action.hotkey();
            assert!(ids.insert(hotkey.id()), "duplicate id for {action:?}");
            assert!(
                combos.insert((hotkey.mods.bits(), hotkey.key)),
                "duplicate keys for {action:?}"
            );
            assert!(hotkey.mods.contains(Modifiers::CONTROL));
            assert!(hotkey.mods.contains(Modifiers::ALT));
            assert_eq!(action_for_id(hotkey.id()), Some(action));
            assert_eq!(table.get(&hotkey.id()), Some(&action));
        }
        assert_eq!(action_for_id(u32::MAX), None);
        // Every label resolves to something in English.
        for action in GlobalAction::ALL {
            assert!(!action.label(Locale::English).is_empty());
            assert!(action.keys().starts_with("Ctrl+"), "{}", action.keys());
        }
    }

    #[test]
    fn dispatching_a_hotkey_queues_its_control_command() {
        let queue = Mutex::new(Vec::new());
        let table = dispatch_table(&BTreeMap::new());
        let play = GlobalAction::PlayPause.hotkey().id();
        let like = GlobalAction::Like.hotkey().id();
        let seek = GlobalAction::SeekBackward.hotkey().id();
        assert!(dispatch(play, &queue, &table));
        assert!(dispatch(like, &queue, &table));
        assert!(dispatch(seek, &queue, &table));
        assert!(!dispatch(u32::MAX, &queue, &table));
        let queued = queue.lock().unwrap();
        assert_eq!(
            *queued,
            [
                ControlCommand::PlayPause,
                ControlCommand::ToggleSaved,
                ControlCommand::SeekBy(-10_000),
            ]
        );
    }

    #[test]
    fn holding_volume_and_seek_repeats_while_playback_does_not() {
        assert!(GlobalAction::VolumeUp.default_hotkey().repeat);
        assert!(GlobalAction::VolumeDown.default_hotkey().repeat);
        assert!(GlobalAction::SeekForward.default_hotkey().repeat);
        assert!(GlobalAction::SeekBackward.default_hotkey().repeat);
        assert!(!GlobalAction::PlayPause.default_hotkey().repeat);
        assert!(!GlobalAction::Next.default_hotkey().repeat);
        assert!(!GlobalAction::Like.default_hotkey().repeat);
    }

    #[test]
    fn the_dialog_lists_every_global_shortcut() {
        let rows = rows(Locale::English, &BTreeMap::new());
        assert_eq!(rows.len(), GlobalAction::ALL.len());
        let play = binding_keys(GlobalAction::PlayPause.default_hotkey());
        assert!(
            rows.iter()
                .any(|(keys, label)| keys == &play && label == "Play or pause")
        );
        assert!(
            rows.iter()
                .any(|(_, label)| label == "Like or unlike the playing song")
        );
    }

    #[test]
    fn custom_bindings_round_trip_and_keep_repeat() {
        let mut custom = BTreeMap::new();
        custom.insert("play_pause".to_string(), "control+alt+KeyP".to_string());
        let clean = sanitize_bindings(custom);
        let play = binding_for(GlobalAction::PlayPause, &clean);
        assert_eq!(play.mods, Modifiers::CONTROL | Modifiers::ALT);
        assert_eq!(play.key, Code::KeyP);
        assert!(!play.repeat);
        assert_eq!(binding_keys(play), "Ctrl+Alt+P");
        let rows = rows(Locale::English, &clean);
        assert!(rows.iter().any(|(keys, _)| keys == "Ctrl+Alt+P"));
        assert!(dispatch_table(&clean).contains_key(&play.id()));
        assert_eq!(
            binding_for(GlobalAction::Next, &clean).key,
            Code::ArrowRight
        );

        // Every default survives a canonical text round trip.
        for action in GlobalAction::ALL {
            let default = action.default_hotkey();
            assert!(!binding_text(default).is_empty());
            assert_eq!(
                parse_binding(&binding_text(default)).unwrap().id(),
                default.id()
            );
        }
        // Volume keeps repeating when bound to another key.
        let mut repeat = BTreeMap::new();
        repeat.insert("volume_up".to_string(), "control+shift+F5".to_string());
        let clean = sanitize_bindings(repeat);
        let up = binding_for(GlobalAction::VolumeUp, &clean);
        assert!(up.repeat);
        assert_eq!(up.key, Code::F5);
        assert_eq!(binding_keys(up), "Ctrl+Shift+F5");
    }

    #[test]
    fn invalid_and_conflicting_bindings_are_ignored() {
        let mut custom = BTreeMap::new();
        custom.insert("play_pause".into(), "KeyP".into()); // no modifier
        custom.insert("next".into(), "shift+KeyN".into()); // Shift alone
        custom.insert("like".into(), "control+alt+KeyM".into()); // mute's default
        custom.insert("unknown_action".into(), "control+alt+KeyU".into());
        custom.insert("show".into(), "not a shortcut".into());
        custom.insert("mute".into(), "control+alt+KeyM".into()); // same as default
        assert!(sanitize_bindings(custom).is_empty());

        let mut custom = BTreeMap::new();
        custom.insert("like".into(), "control+alt+KeyP".into());
        custom.insert("mute".into(), "control+alt+KeyP".into()); // duplicates like
        let clean = sanitize_bindings(custom.clone());
        assert_eq!(
            clean.get("like").map(String::as_str),
            Some("control+alt+KeyP")
        );
        assert!(!clean.contains_key("mute"));
        let candidate = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyP);
        assert_eq!(
            conflict(GlobalAction::Shuffle, candidate, &clean),
            Some(GlobalAction::Like)
        );
        assert_eq!(conflict(GlobalAction::Like, candidate, &clean), None);
    }

    #[test]
    fn egui_keys_and_modifiers_map_to_system_hotkeys() {
        assert_eq!(code_from_egui(egui::Key::P), Some(Code::KeyP));
        assert_eq!(code_from_egui(egui::Key::Num5), Some(Code::Digit5));
        assert_eq!(code_from_egui(egui::Key::ArrowLeft), Some(Code::ArrowLeft));
        assert_eq!(code_from_egui(egui::Key::F12), Some(Code::F12));
        assert_eq!(code_from_egui(egui::Key::Space), Some(Code::Space));
        assert_eq!(code_from_egui(egui::Key::Questionmark), Some(Code::Slash));
        assert_eq!(code_from_egui(egui::Key::Plus), Some(Code::Equal));
        assert_eq!(code_from_egui(egui::Key::F35), Some(Code::F35));
        assert_eq!(code_from_egui(egui::Key::Copy), None);
        let mods = egui::Modifiers {
            alt: true,
            ctrl: true,
            shift: true,
            mac_cmd: false,
            command: true,
        };
        let mapped = modifiers_from_egui(mods);
        assert_eq!(
            mapped,
            Modifiers::ALT | Modifiers::CONTROL | Modifiers::SHIFT
        );
        assert!(parse_binding("shift+KeyN").is_none());
        assert!(parse_binding("meta+KeyK").is_some());
        assert!(parse_binding("ctrl+alt+KeyA").is_some());
    }

    #[test]
    fn enabling_before_start_only_remembers_the_choice() {
        let mut hotkeys = GlobalHotkeys::default();
        hotkeys.set_enabled(true);
        assert!(hotkeys.manager.is_none());
        assert!(hotkeys.registered.is_empty());
        hotkeys.set_enabled(false);
        assert!(hotkeys.failed().is_empty());
        assert!(hotkeys.error().is_none());
    }

    #[test]
    fn capture_state_releases_and_reports_without_starting_the_manager() {
        let mut hotkeys = GlobalHotkeys::default();
        hotkeys.set_enabled(true);
        hotkeys.start_capture(GlobalAction::Like);
        assert_eq!(hotkeys.capturing(), Some(GlobalAction::Like));
        assert!(hotkeys.capture_error().is_none());
        hotkeys.set_capture_error("taken".into());
        assert_eq!(hotkeys.capture_error(), Some("taken"));
        hotkeys.cancel_capture();
        assert_eq!(hotkeys.capturing(), None);
        assert!(hotkeys.capture_error().is_none());
        // Demo and tests never open a manager.
        assert!(hotkeys.manager.is_none());
    }
}
