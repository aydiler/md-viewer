// SPDX-License-Identifier: GPL-3.0-or-later
use egui::Context;
use std::sync::mpsc::{self, Receiver};

pub(crate) struct SystemTheme {
    updates: Receiver<bool>,
    dark: Option<bool>,
}

impl SystemTheme {
    pub(crate) fn new(ctx: Context) -> Self {
        let (tx, updates) = mpsc::channel();
        #[cfg(target_os = "linux")]
        let _ = std::thread::Builder::new()
            .name("system-theme".into())
            .spawn(move || {
                if let Err(error) = watch_portal(tx, ctx) {
                    log::debug!("System appearance portal unavailable: {error}");
                }
            });
        #[cfg(not(target_os = "linux"))]
        let _ = (tx, ctx);
        Self {
            updates,
            dark: None,
        }
    }

    pub(crate) fn apply(&mut self, ctx: &Context, follow_system: bool, current_dark: bool) -> bool {
        let system_dark = self.dark_mode(ctx);
        let dark = if follow_system {
            system_dark.unwrap_or(current_dark)
        } else {
            current_dark
        };
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        dark
    }

    fn dark_mode(&mut self, ctx: &Context) -> Option<bool> {
        self.dark = self.updates.try_iter().last().or(self.dark);
        self.dark
            .or_else(|| ctx.system_theme().map(|theme| theme == egui::Theme::Dark))
    }
}

#[cfg(target_os = "linux")]
fn portal_dark(value: u32) -> bool {
    value == 1
}

#[cfg(target_os = "linux")]
fn watch_portal(tx: mpsc::Sender<bool>, ctx: Context) -> zbus::Result<()> {
    use zbus::{
        blocking::{Connection, Proxy},
        zvariant::OwnedValue,
    };
    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";
    let connection = Connection::session()?;
    let proxy = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    let signals = proxy.receive_signal_with_args("SettingChanged", &[(0, NAMESPACE), (1, KEY)])?;
    let initial: OwnedValue = proxy
        .call("ReadOne", &(NAMESPACE, KEY))
        .or_else(|_| proxy.call("Read", &(NAMESPACE, KEY)))?;
    let changes = signals.filter_map(|signal| {
        signal
            .body()
            .deserialize::<(&str, &str, OwnedValue)>()
            .ok()
            .map(|(_, _, value)| value)
    });
    for value in std::iter::once(initial).chain(changes) {
        if let Ok(value) = value.downcast_ref::<u32>() {
            if tx.send(portal_dark(value)).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn both_portal_read_versions_decode_the_color_scheme() {
        use zbus::zvariant::{OwnedValue, Value};
        let modern = OwnedValue::from(1u32);
        let legacy = OwnedValue::try_from(Value::Value(Box::new(Value::U32(2)))).unwrap();
        assert!(modern.downcast_ref::<u32>().map(portal_dark).unwrap());
        assert!(!legacy.downcast_ref::<u32>().map(portal_dark).unwrap());
    }

    #[test]
    fn portal_color_scheme_uses_light_as_the_default_for_no_preference() {
        assert!(portal_dark(1));
        assert!(!portal_dark(2));
        assert!(!portal_dark(0));
        assert!(!portal_dark(3));
    }

    #[test]
    fn live_system_changes_switch_the_active_style_and_allow_a_manual_override() {
        let ctx = Context::default();
        let (tx, updates) = mpsc::channel();
        let mut theme = SystemTheme {
            updates,
            dark: None,
        };
        for dark in [true, false, true] {
            tx.send(dark).unwrap();
            assert_eq!(theme.apply(&ctx, true, !dark), dark);
            assert_eq!(
                ctx.theme(),
                if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                }
            );
            assert_eq!(ctx.global_style().visuals.dark_mode, dark);
        }
        tx.send(false).unwrap();
        assert!(theme.apply(&ctx, false, true));
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        assert!(!theme.apply(&ctx, true, true));
        assert_eq!(ctx.theme(), egui::Theme::Light);
    }

    #[test]
    fn latest_system_change_wins_and_native_theme_is_used_before_portal_updates() {
        let ctx = Context::default();
        let (tx, updates) = mpsc::channel();
        let mut theme = SystemTheme {
            updates,
            dark: None,
        };
        assert_eq!(
            theme.dark_mode(&ctx),
            ctx.system_theme().map(|t| t == egui::Theme::Dark)
        );
        tx.send(true).unwrap();
        assert_eq!(theme.dark_mode(&ctx), Some(true));
        tx.send(true).unwrap();
        tx.send(false).unwrap();
        assert_eq!(theme.dark_mode(&ctx), Some(false));
    }

    #[test]
    fn system_theme_changes_preserve_the_selected_text_size() {
        let ctx = Context::default();
        ctx.set_theme(egui::Theme::Dark);
        crate::system_fonts::install_fonts(
            &ctx,
            egui::FontDefinitions::default(),
            crate::system_fonts::TextSizeClass::Huge,
        );
        let (tx, updates) = mpsc::channel();
        let mut theme = SystemTheme {
            updates,
            dark: None,
        };
        for dark in [true, false, true] {
            tx.send(dark).unwrap();
            theme.apply(&ctx, true, !dark);
            let style = ctx.global_style();
            assert_eq!(style.text_styles[&egui::TextStyle::Body].size, 24.0);
            assert_eq!(style.text_styles[&egui::TextStyle::Monospace].size, 22.0);
        }
    }
}
