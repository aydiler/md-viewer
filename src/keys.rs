//! Shortcuts on a Mac (devlog 286): the app's take Cmd there as well as Ctrl,
//! and are named with Cmd.

use crate::egui::Modifiers;
use std::borrow::Cow;

/// The modifiers as the shortcuts ask for them: a Mac's Cmd counts as Ctrl.
/// Not for a text field's own keys, where Ctrl+K and Ctrl+W delete.
pub(crate) fn shortcut(mut modifiers: Modifiers) -> Modifiers {
    modifiers.ctrl |= modifiers.mac_cmd;
    modifiers
}

/// `text`, which names keys ("Ctrl+O"), as they are called on this system.
pub(crate) fn named(text: &str) -> Cow<'_, str> {
    named_on(text, cfg!(target_os = "macos"))
}

fn named_on(text: &str, mac: bool) -> Cow<'_, str> {
    if !mac || !(text.contains("Ctrl+") || text.contains("Alt+")) {
        return Cow::Borrowed(text);
    }
    // Cmd+Tab goes to another program.
    let tabs = text.contains("Tab");
    let text = text.replace("Alt+", "Option+");
    Cow::Owned(if tabs {
        text
    } else {
        text.replace("Ctrl+", "Cmd+")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_counts_as_ctrl() {
        let cmd = Modifiers {
            mac_cmd: true,
            command: true,
            shift: true,
            ..Modifiers::NONE
        };
        assert!(shortcut(cmd).ctrl && shortcut(cmd).shift);
        assert!(!shortcut(Modifiers::ALT).ctrl);
        assert_eq!(shortcut(Modifiers::CTRL), Modifiers::CTRL);
    }

    #[test]
    fn keys_have_their_names() {
        assert_eq!(named_on("Find (Ctrl+Shift+F)", true), "Find (Cmd+Shift+F)");
        assert_eq!(named_on("Alt+←", true), "Option+←");
        assert_eq!(named_on("Ctrl+Shift+Tab", true), "Ctrl+Shift+Tab");
        assert_eq!(named_on("Ctrl+O", false), "Ctrl+O");
    }
}
