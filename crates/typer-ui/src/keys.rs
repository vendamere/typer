//! What each key press means.
//!
//! Ordinary text is not handled here: those keys are left to reach the hidden input, whose
//! `beforeinput` and `compositionend` events carry the text. Keys that don't type are handled
//! on `keydown`, because WebKit sends no `beforeinput` for Enter in an `<input>`, or for
//! Backspace when the input is empty.

use typer_core::InputEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Other,
}

impl Platform {
    pub fn from_user_agent(user_agent: &str) -> Platform {
        if user_agent.contains("Macintosh") || user_agent.contains("Mac OS X") {
            Platform::Mac
        } else {
            Platform::Other
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Press<'a> {
    /// `KeyboardEvent.key`.
    pub key: &'a str,
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flip {
    Back,
    Forward,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// A modifier on its own. It doesn't cancel a pending command.
    Ignore,
    /// Types text: let it through to the hidden input.
    Type,
    Edit(InputEvent),
    /// Strikes the selection, or does this if there isn't one.
    StrikeSelectionOr(InputEvent),
    Flip(Flip),
    /// A key with no meaning in typer whose default action is suppressed.
    Blocked,
    /// A key with no meaning in typer that is left to the browser (copy, reload, ...).
    PassThrough,
}

const MODIFIERS: &[&str] = &[
    "Shift",
    "Control",
    "Alt",
    "AltGraph",
    "Meta",
    "OS",
    "CapsLock",
    "Fn",
    "FnLock",
    "NumLock",
    "ScrollLock",
];

/// Keys that would edit, scroll, move focus or navigate.
const BLOCKED_KEYS: &[&str] = &[
    "Tab",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
];

/// Letters that, with Cmd or Ctrl, are editing shortcuts (select all, undo, redo, paste, cut,
/// underline) or would save the web page.
const BLOCKED_SHORTCUTS: &[&str] = &["a", "z", "y", "v", "x", "u", "s"];

pub fn action(press: Press<'_>, platform: Platform) -> Action {
    let Press {
        key,
        meta,
        ctrl,
        alt,
        shift,
    } = press;
    let mac = platform == Platform::Mac;

    if MODIFIERS.contains(&key) {
        return Action::Ignore;
    }
    match key {
        "Escape" => return Action::Edit(InputEvent::Esc),
        "Backspace" => {
            let word = if mac {
                alt && !meta && !ctrl
            } else {
                (alt != ctrl) && !meta && !shift
            };
            return if word {
                Action::StrikeSelectionOr(InputEvent::StrikeWord)
            } else if meta || ctrl || alt {
                // In particular Cmd+Backspace: striking a paragraph takes a deliberate `Esc p`.
                Action::Blocked
            } else {
                Action::StrikeSelectionOr(InputEvent::Backspace)
            };
        }
        "Enter" | "Delete" => {
            return if meta || ctrl || alt {
                Action::Blocked
            } else if key == "Enter" {
                Action::StrikeSelectionOr(InputEvent::Enter)
            } else {
                Action::StrikeSelectionOr(InputEvent::OtherKey)
            };
        }
        "Tab" if !(meta || ctrl || alt || shift) => return Action::Edit(InputEvent::Tab),
        "ArrowLeft" if !(meta || ctrl || alt || shift) => return Action::Flip(Flip::Back),
        "ArrowRight" if !(meta || ctrl || alt || shift) => return Action::Flip(Flip::Forward),
        _ if BLOCKED_KEYS.contains(&key) => return Action::Blocked,
        _ => {}
    }

    // Named keys are ASCII words ("F5", "Insert"); anything that types is a single character.
    let types = key.chars().count() == 1 || !key.is_ascii() || key == "Dead" || key == "Process";
    // Off macOS, AltGr reports as Ctrl+Alt and types characters such as @ and €.
    let alt_gr = !mac && ctrl && alt && !meta;
    if !(meta || ctrl) || alt_gr {
        return if types || key == "Unidentified" {
            Action::Type
        } else {
            Action::PassThrough
        };
    }

    // macOS uses Cmd only; its Ctrl+letter keys are text-movement and deletion bindings.
    if mac && ctrl && !meta {
        return if types {
            Action::Blocked
        } else {
            Action::PassThrough
        };
    }

    let primary = if mac { meta && !ctrl } else { ctrl && !meta };
    let letter = key.to_ascii_lowercase();
    match letter.as_str() {
        "b" if primary && !alt && !shift => Action::Edit(InputEvent::ToggleBold),
        "i" if primary && !alt && !shift => Action::Edit(InputEvent::ToggleItalic),
        l if primary && !alt && BLOCKED_SHORTCUTS.contains(&l) => Action::Blocked,
        _ => Action::PassThrough,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Platform::{Mac, Other};

    /// `action` for a key written like `cmd+shift+z`.
    fn press(keys: &str, platform: Platform) -> Action {
        let mut press = Press::default();
        for part in keys.split('+') {
            match part {
                "cmd" => press.meta = true,
                "ctrl" => press.ctrl = true,
                "alt" => press.alt = true,
                "shift" => press.shift = true,
                key => press.key = key,
            }
        }
        action(press, platform)
    }

    #[test]
    fn text_is_left_to_the_input() {
        for platform in [Mac, Other] {
            for key in ["a", "shift+A", " ", "é", "日", "Dead", "Process"] {
                assert_eq!(press(key, platform), Action::Type, "{key} {platform:?}");
            }
        }
        assert_eq!(press("alt+å", Mac), Action::Type);
        assert_eq!(press("ctrl+alt+@", Other), Action::Type, "AltGr");
    }

    #[test]
    fn strike_keys_strike_the_selection_first() {
        for platform in [Mac, Other] {
            for (key, otherwise) in [
                ("Backspace", InputEvent::Backspace),
                ("shift+Backspace", InputEvent::Backspace),
                ("Enter", InputEvent::Enter),
                ("Delete", InputEvent::OtherKey),
                ("alt+Backspace", InputEvent::StrikeWord),
            ] {
                assert_eq!(
                    press(key, platform),
                    Action::StrikeSelectionOr(otherwise),
                    "{key} {platform:?}"
                );
            }
        }
    }

    #[test]
    fn ctrl_backspace_strikes_a_word_only_off_macos() {
        assert_eq!(
            press("ctrl+Backspace", Other),
            Action::StrikeSelectionOr(InputEvent::StrikeWord)
        );
        assert_eq!(press("ctrl+Backspace", Mac), Action::Blocked);
    }

    #[test]
    fn no_shortcut_strikes_a_paragraph() {
        for platform in [Mac, Other] {
            for key in [
                "cmd+Backspace",
                "cmd+shift+Backspace",
                "cmd+alt+Backspace",
                "cmd+ctrl+Backspace",
            ] {
                assert_eq!(press(key, platform), Action::Blocked, "{key} {platform:?}");
            }
        }
        assert_eq!(press("ctrl+shift+Backspace", Other), Action::Blocked);
    }

    #[test]
    fn toggles_use_cmd_on_macos_and_ctrl_elsewhere() {
        let bold = Action::Edit(InputEvent::ToggleBold);
        let italic = Action::Edit(InputEvent::ToggleItalic);
        assert_eq!(press("cmd+b", Mac), bold);
        assert_eq!(press("cmd+I", Mac), italic, "Caps Lock");
        assert_eq!(press("ctrl+b", Other), bold);
        assert_eq!(press("ctrl+i", Other), italic);
        assert_eq!(press("ctrl+b", Mac), Action::Blocked);
        assert_eq!(press("cmd+b", Other), Action::PassThrough);
        assert_eq!(
            press("cmd+alt+i", Mac),
            Action::PassThrough,
            "developer tools"
        );
        assert_eq!(
            press("ctrl+shift+I", Other),
            Action::PassThrough,
            "developer tools"
        );
    }

    #[test]
    fn editing_shortcuts_are_blocked() {
        for key in ["a", "z", "shift+Z", "y", "v", "shift+V", "x", "u", "s"] {
            assert_eq!(press(&format!("cmd+{key}"), Mac), Action::Blocked, "{key}");
            assert_eq!(
                press(&format!("ctrl+{key}"), Other),
                Action::Blocked,
                "{key}"
            );
        }
        for key in ["h", "k", "d", "t", "o"] {
            assert_eq!(press(&format!("ctrl+{key}"), Mac), Action::Blocked, "{key}");
        }
    }

    #[test]
    fn browser_shortcuts_pass_through() {
        for key in ["cmd+c", "cmd+r", "cmd+w", "cmd+q", "F5"] {
            assert_eq!(press(key, Mac), Action::PassThrough, "{key}");
        }
    }

    #[test]
    fn plain_arrows_flip_and_other_movement_is_blocked() {
        assert_eq!(press("ArrowLeft", Mac), Action::Flip(Flip::Back));
        assert_eq!(press("ArrowRight", Mac), Action::Flip(Flip::Forward));
        for key in [
            "shift+ArrowLeft",
            "cmd+ArrowLeft",
            "alt+ArrowLeft",
            "ArrowUp",
            "shift+Tab",
            "alt+Tab",
            "Home",
        ] {
            assert_eq!(press(key, Mac), Action::Blocked, "{key}");
        }
    }

    #[test]
    fn tab_types() {
        for platform in [Mac, Other] {
            assert_eq!(press("Tab", platform), Action::Edit(InputEvent::Tab));
        }
    }

    #[test]
    fn modifiers_alone_are_ignored() {
        for key in [
            "shift+Shift",
            "cmd+Meta",
            "ctrl+Control",
            "alt+Alt",
            "CapsLock",
        ] {
            assert_eq!(press(key, Mac), Action::Ignore, "{key}");
        }
    }

    #[test]
    fn the_platform_comes_from_the_user_agent() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15";
        assert_eq!(Platform::from_user_agent(mac), Mac);
        assert_eq!(
            Platform::from_user_agent("Mozilla/5.0 (X11; Linux x86_64)"),
            Other
        );
    }
}
