//! System-wide shortcuts that control playback while fastify++ is in the
//! background.
//!
//! Every shortcut uses Ctrl+Alt (Ctrl+Option on macOS) so the arrow cluster,
//! Space and a few letters cover playback, volume, seeking and saving with one
//! hand. The bindings are fixed; the person turns the whole set on or off in
//! Settings, and `prefs.json` remembers the choice.
//!
//! Events arrive on the UI thread through the same control queue as the
//! command-line client and media keys, so nothing here touches playback state
//! directly.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::backend::Waker;
use crate::i18n::{Locale, gettext};
use crate::single_instance::ControlCommand;

/// The modifier every global shortcut carries.
pub const MODIFIERS: Modifiers = Modifiers::CONTROL.union(Modifiers::ALT);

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

    /// The key and whether holding it repeats.
    pub fn hotkey(self) -> HotKey {
        let (key, repeat) = match self {
            Self::PlayPause => (Code::Space, false),
            Self::Next => (Code::ArrowRight, false),
            Self::Previous => (Code::ArrowLeft, false),
            Self::VolumeUp => (Code::ArrowUp, true),
            Self::VolumeDown => (Code::ArrowDown, true),
            Self::Mute => (Code::KeyM, false),
            Self::Like => (Code::KeyL, false),
            Self::Shuffle => (Code::KeyS, false),
            Self::Repeat => (Code::KeyR, false),
            Self::SeekForward => (Code::ArrowRight, true),
            Self::SeekBackward => (Code::ArrowLeft, true),
            Self::Show => (Code::KeyF, false),
        };
        let mods = if matches!(self, Self::SeekForward | Self::SeekBackward) {
            MODIFIERS.union(Modifiers::SHIFT)
        } else {
            MODIFIERS
        };
        HotKey::new_with_repeat(Some(mods), key, repeat)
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

    /// The keys as the keyboard prints them. Key names stay untranslated.
    pub fn keys(self) -> &'static str {
        if cfg!(target_os = "macos") {
            match self {
                Self::PlayPause => "Ctrl+Option+Space",
                Self::Next => "Ctrl+Option+→",
                Self::Previous => "Ctrl+Option+←",
                Self::VolumeUp => "Ctrl+Option+↑",
                Self::VolumeDown => "Ctrl+Option+↓",
                Self::Mute => "Ctrl+Option+M",
                Self::Like => "Ctrl+Option+L",
                Self::Shuffle => "Ctrl+Option+S",
                Self::Repeat => "Ctrl+Option+R",
                Self::SeekForward => "Ctrl+Option+Shift+→",
                Self::SeekBackward => "Ctrl+Option+Shift+←",
                Self::Show => "Ctrl+Option+F",
            }
        } else {
            match self {
                Self::PlayPause => "Ctrl+Alt+Space",
                Self::Next => "Ctrl+Alt+→",
                Self::Previous => "Ctrl+Alt+←",
                Self::VolumeUp => "Ctrl+Alt+↑",
                Self::VolumeDown => "Ctrl+Alt+↓",
                Self::Mute => "Ctrl+Alt+M",
                Self::Like => "Ctrl+Alt+L",
                Self::Shuffle => "Ctrl+Alt+S",
                Self::Repeat => "Ctrl+Alt+R",
                Self::SeekForward => "Ctrl+Alt+Shift+→",
                Self::SeekBackward => "Ctrl+Alt+Shift+←",
                Self::Show => "Ctrl+Alt+F",
            }
        }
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

/// The rows of the global shortcuts section in the Keyboard shortcuts dialog.
pub fn rows(
    locale: Locale,
) -> Vec<(
    std::borrow::Cow<'static, str>,
    std::borrow::Cow<'static, str>,
)> {
    GlobalAction::ALL
        .into_iter()
        .map(|action| (action.keys().into(), action.label(locale)))
        .collect()
}

/// The action for a registered hotkey's id, if it is one of ours.
pub fn action_for_id(id: u32) -> Option<GlobalAction> {
    GlobalAction::ALL
        .into_iter()
        .find(|action| action.hotkey().id() == id)
}

/// Queues the command for a hotkey event. Returns whether the id was ours.
pub fn dispatch(id: u32, queue: &Mutex<Vec<ControlCommand>>) -> bool {
    let Some(action) = action_for_id(id) else {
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

fn spawn_listener(queue: Arc<Mutex<Vec<ControlCommand>>>, waker: Waker) {
    if LISTENER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let receiver = GlobalHotKeyEvent::receiver().clone();
    let spawned = std::thread::Builder::new()
        .name("global-hotkeys".into())
        .spawn(move || {
            while let Ok(event) = receiver.recv() {
                if event.state() == HotKeyState::Pressed && dispatch(event.id(), &queue) {
                    waker.wake();
                }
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
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    failed: Vec<GlobalAction>,
    error: Option<String>,
}

impl GlobalHotkeys {
    /// Wires the listener to the control queue. Called once by the real app
    /// on the UI thread; tests and the demo never start it.
    pub fn start(&mut self, queue: Arc<Mutex<Vec<ControlCommand>>>, waker: Waker) {
        self.queue = Some(queue.clone());
        spawn_listener(queue, waker);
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

    /// The shortcuts another app already owns, if any.
    pub fn failed(&self) -> &[GlobalAction] {
        &self.failed
    }

    /// Why the manager could not be created, if it failed.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn apply(&mut self) {
        if let Some(manager) = &self.manager {
            for key in self.registered.drain(..) {
                if let Err(error) = manager.unregister(key) {
                    log::debug!("unable to release a global shortcut: {error}");
                }
            }
        }
        self.failed.clear();
        self.error = None;
        if !self.wanted || !supported() {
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
            let key = action.hotkey();
            match manager.register(key) {
                Ok(()) => self.registered.push(key),
                Err(error) => {
                    log::warn!("global shortcut {} is unavailable: {error}", action.keys());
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
        }
        assert_eq!(action_for_id(u32::MAX), None);
        // Every label resolves to something in English.
        for action in GlobalAction::ALL {
            assert!(!action.label(Locale::English).is_empty());
            assert!(action.keys().starts_with("Ctrl+"));
        }
    }

    #[test]
    fn dispatching_a_hotkey_queues_its_control_command() {
        let queue = Mutex::new(Vec::new());
        let play = GlobalAction::PlayPause.hotkey().id();
        let like = GlobalAction::Like.hotkey().id();
        let seek = GlobalAction::SeekBackward.hotkey().id();
        assert!(dispatch(play, &queue));
        assert!(dispatch(like, &queue));
        assert!(dispatch(seek, &queue));
        assert!(!dispatch(u32::MAX, &queue));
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
        assert!(GlobalAction::VolumeUp.hotkey().repeat);
        assert!(GlobalAction::VolumeDown.hotkey().repeat);
        assert!(GlobalAction::SeekForward.hotkey().repeat);
        assert!(GlobalAction::SeekBackward.hotkey().repeat);
        assert!(!GlobalAction::PlayPause.hotkey().repeat);
        assert!(!GlobalAction::Next.hotkey().repeat);
        assert!(!GlobalAction::Like.hotkey().repeat);
    }

    #[test]
    fn the_dialog_lists_every_global_shortcut() {
        let rows = rows(Locale::English);
        assert_eq!(rows.len(), GlobalAction::ALL.len());
        let play = if cfg!(target_os = "macos") {
            "Ctrl+Option+Space"
        } else {
            "Ctrl+Alt+Space"
        };
        assert!(
            rows.iter()
                .any(|(keys, label)| keys == play && label == "Play or pause")
        );
        assert!(
            rows.iter()
                .any(|(_, label)| label == "Like or unlike the playing song")
        );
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
}
