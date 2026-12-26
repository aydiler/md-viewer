// SPDX-License-Identifier: GPL-3.0-or-later
//! Heading anchors as GitHub makes them (devlog 188), shared by the HTML
//! export's heading ids, the outline's "Copy Link to Heading" and `#fragment`
//! navigation, so a link copied from md-viewer lands on the same heading
//! there, in the exported page and on GitHub.

use std::collections::HashMap;

/// A heading's anchor slug: its text trimmed and lower-cased; letters,
/// digits, `-` and `_` kept; each whitespace character a `-`; anything else
/// dropped. `Settings & Config` → `settings--config`.
pub fn heading_slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c)
            } else if c.is_whitespace() {
                Some('-')
            } else {
                None
            }
        })
        .collect()
}

/// The anchors of a document's headings, given in document order: a repeated
/// slug gets `-1`, `-2` … as on GitHub, and a heading with an explicit
/// `{#id}` keeps it.
#[derive(Default)]
pub struct HeadingAnchors {
    seen: HashMap<String, usize>,
}

impl HeadingAnchors {
    pub fn new() -> Self {
        Self::default()
    }

    /// The anchor of the next heading: its explicit id if it has one, else
    /// its slug with a repeat suffix.
    pub fn next(&mut self, text: &str, explicit_id: Option<&str>) -> String {
        if let Some(id) = explicit_id {
            self.seen.entry(id.to_owned()).or_insert(1);
            return id.to_owned();
        }
        let base = heading_slug(text);
        let count = self.seen.entry(base.clone()).or_insert(0);
        let anchor = if *count == 0 {
            base
        } else {
            format!("{base}-{count}")
        };
        *count += 1;
        anchor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_follow_github() {
        for (title, slug) in [
            ("Hello World", "hello-world"),
            ("Settings & Config", "settings--config"),
            ("C++ & Rust?", "c--rust"),
            ("42. The Meta", "42-the-meta"),
            ("A -- B_c", "a----b_c"),
            ("Ünïcode Tïtle", "ünïcode-tïtle"),
            ("  padded  ", "padded"),
            ("日本語の見出し", "日本語の見出し"),
        ] {
            assert_eq!(heading_slug(title), slug, "{title:?}");
        }
    }

    #[test]
    fn repeats_are_numbered_and_explicit_ids_kept() {
        let mut anchors = HeadingAnchors::new();
        assert_eq!(anchors.next("Setup", None), "setup");
        assert_eq!(anchors.next("Setup", None), "setup-1");
        assert_eq!(anchors.next("setup!", None), "setup-2");
        assert_eq!(anchors.next("Anything", Some("custom")), "custom");
        assert_eq!(anchors.next("Other", None), "other");
    }

    #[test]
    fn a_slug_is_its_own_slug() {
        for anchor in ["setup-1", "settings--config", "ünïcode-tïtle", "a----b_c"] {
            assert_eq!(heading_slug(anchor), anchor);
        }
    }
}
