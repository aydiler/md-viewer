//! Code color themes: a theme change highlights code blocks again, and a
//! theme parsed elsewhere can be added to a cache.
#![cfg(feature = "better_syntax_highlighting")]

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect};
use egui_commonmark_extended::{
    bundled_syntax_themes, parse_syntax_theme, CommonMarkCache, CommonMarkViewer,
};

const MD: &str = "```rs\nfn main() {\n    let x = \"text\";\n}\n```\n";

fn frame(ctx: &Context, cache: &mut CommonMarkCache, theme: &str) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 400.0))),
        ..Default::default()
    };
    ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .syntax_theme_dark(theme)
                .syntax_theme_light(theme)
                .show(ui, cache, MD);
        });
    });
}

#[test]
fn a_theme_change_highlights_the_code_again() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    frame(&ctx, &mut cache, "base16-ocean.dark");
    assert_eq!(cache.highlighted_code_block_count(), 1);
    frame(&ctx, &mut cache, "base16-ocean.dark");
    assert_eq!(
        cache.highlighted_code_block_count(),
        1,
        "same theme: reused"
    );
    frame(&ctx, &mut cache, "InspiredGitHub");
    assert_eq!(
        cache.highlighted_code_block_count(),
        2,
        "another theme must not reuse the first theme's colors"
    );
}

#[test]
fn bundled_themes_are_listed_and_a_parsed_theme_can_be_added() {
    let names = bundled_syntax_themes();
    assert!(names.iter().any(|n| n == "base16-ocean.dark"), "{names:?}");
    assert!(names.iter().any(|n| n == "InspiredGitHub"), "{names:?}");
    assert!(names.windows(2).all(|w| w[0] <= w[1]), "sorted: {names:?}");

    let theme = parse_syntax_theme(THEME.as_bytes()).expect("a valid .tmTheme parses");
    let mut cache = CommonMarkCache::default();
    assert!(!cache.has_syntax_theme("Mine"));
    cache.add_syntax_theme("Mine", theme);
    assert!(cache.has_syntax_theme("Mine"));
    assert!(cache.has_syntax_theme("base16-ocean.light"));

    assert!(parse_syntax_theme(b"not a plist").is_err());
}

const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>name</key><string>Mine</string>
  <key>settings</key>
  <array>
    <dict>
      <key>settings</key>
      <dict>
        <key>background</key><string>#101010</string>
        <key>foreground</key><string>#E0E0E0</string>
      </dict>
    </dict>
    <dict>
      <key>scope</key><string>string</string>
      <key>settings</key>
      <dict><key>foreground</key><string>#FF8800</string></dict>
    </dict>
  </array>
</dict>
</plist>
"#;

/// The text colours a code block is drawn in.
fn code_colors(md: &str, theme: &str) -> std::collections::BTreeSet<[u8; 4]> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 400.0))),
        ..Default::default()
    };
    let output = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .syntax_theme_dark(theme)
                .syntax_theme_light(theme)
                .show(ui, &mut cache, md);
        });
    });
    let mut colors = std::collections::BTreeSet::new();
    for clipped in &output.shapes {
        if let egui::Shape::Text(text) = &clipped.shape {
            if text.galley.job.text.contains("let x") {
                for section in &text.galley.job.sections {
                    colors.insert(section.format.color.to_array());
                }
            }
        }
    }
    colors
}

#[test]
fn a_language_named_in_full_is_highlighted_with_the_theme() {
    // ```rust and ```rs are the same syntax: both take the theme's colours.
    let by_name = code_colors(MD, "InspiredGitHub");
    let by_extension = code_colors(&MD.replacen("```rs", "```rs", 1), "InspiredGitHub");
    let full_name = code_colors(&MD.replacen("```rs", "```rust", 1), "InspiredGitHub");
    assert!(by_name.len() > 2, "{by_name:?}");
    assert_eq!(full_name, by_extension);
    // And another theme gives other colours.
    assert_ne!(
        full_name,
        code_colors(&MD.replacen("```rs", "```rust", 1), "base16-ocean.dark")
    );
}
