// SPDX-License-Identifier: GPL-3.0-or-later
//! `[[wikilinks]]` render as links that follow on click (devlog 149), in
//! left-to-right and right-to-left text, while text that only spells the
//! brackets does not.
//!
//! A click sets the link hook registered for the destination the renderer
//! gives a wikilink, `[[target]]`; md-viewer registers one for every wikilink
//! in a document. Right-to-left hit-testing needs the bidi-aware epaint in
//! `crates/epaint`, which is why this test lives in the root workspace, like
//! `tests/rtl_links.rs`.

use egui::{vec2, CentralPanel, Context, Event, PointerButton, Pos2, RawInput, Rect, Shape};
use egui_commonmark_extended::{wikilink_destination, CommonMarkCache, CommonMarkViewer};
use std::sync::Arc;

fn input(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
        events,
        ..Default::default()
    }
}

/// One frame; returns every painted text galley with its position.
fn frame(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    markdown: &str,
    events: Vec<Event>,
) -> Vec<(Pos2, Arc<egui::Galley>)> {
    let mut out = ctx.run_pass(input(events), |ctx| {
        ctx.root_ui(|root| {
            CentralPanel::default().show(root, |ui| {
                CommonMarkViewer::new()
                    .default_width(Some(600))
                    .wikilinks(true)
                    .show_scrollable("wikilinks", ui, cache, markdown);
            });
        });
    });
    out.textures_delta.clear();
    let mut texts = Vec::new();
    fn collect(shape: &Shape, texts: &mut Vec<(Pos2, Arc<egui::Galley>)>) {
        match shape {
            Shape::Text(t) => texts.push((t.pos, t.galley.clone())),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, texts)),
            _ => {}
        }
    }
    for clipped in out.shapes {
        collect(&clipped.shape, &mut texts);
    }
    texts
}

/// Render `markdown` with a hook for each target in `targets`, click the
/// first glyph `chr` of the galley whose text contains `shown`, and report
/// which hooks fired.
fn click(markdown: &str, targets: &[&str], shown: &str, chr: char) -> Vec<String> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let mut hooks: Vec<String> = targets.iter().map(|t| wikilink_destination(t)).collect();
    hooks.sort();
    hooks.dedup();
    for hook in &hooks {
        cache.add_link_hook(hook.clone());
    }
    let painted = frame(&ctx, &mut cache, markdown, vec![]);
    let (pos, galley) = painted
        .iter()
        .find(|(_, g)| g.job.text.contains(shown))
        .unwrap_or_else(|| panic!("{shown:?} not painted in {markdown:?}"));
    let (row, glyph) = galley
        .rows
        .iter()
        .find_map(|row| row.glyphs.iter().find(|g| g.chr == chr).map(|g| (row, g)))
        .expect("glyph");
    let at =
        *pos + row.pos.to_vec2() + vec2(glyph.pos.x + glyph.advance_width / 2.0, row.size.y / 2.0);
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(
        &ctx,
        &mut cache,
        markdown,
        vec![Event::PointerMoved(at), button(true)],
    );
    frame(&ctx, &mut cache, markdown, vec![button(false)]);
    hooks
        .into_iter()
        .filter(|hook| cache.get_link_hook(hook) == Some(true))
        .collect()
}

#[test]
fn every_wikilink_form_is_a_link_to_its_target() {
    // (markdown, its target, the text it shows)
    let forms = [
        ("[[name]]", "name", "name"),
        ("[[name|a label]]", "name", "a label"),
        ("[[name#Heading]]", "name#Heading", "name#Heading"),
        ("[[#Heading]]", "#Heading", "#Heading"),
        ("[[name.md]]", "name.md", "name.md"),
        ("[[folder/My Note]]", "folder/My Note", "folder/My Note"),
        // an embed that names no image is shown as a link
        ("![[note|Note]]", "note", "Note"),
    ];
    let targets: Vec<&str> = forms.iter().map(|(_, target, _)| *target).collect();
    for (markdown, target, shown) in forms {
        let document = format!("Before {markdown} after.\n");
        let chr = shown.chars().next().unwrap();
        assert_eq!(
            click(&document, &targets, shown, chr),
            [wikilink_destination(target)],
            "{markdown:?}"
        );
    }
}

#[test]
fn a_wikilink_in_right_to_left_text_follows_on_click() {
    let document = "English paragraph first.\n\nשלום [[other|קישור]] עולם\n";
    // 'ק' occurs only in the link text, 'ל' only outside it.
    assert_eq!(
        click(document, &["other"], "קישור", 'ק'),
        [wikilink_destination("other")]
    );
    assert!(click(document, &["other"], "קישור", 'ל').is_empty());
}

#[test]
fn text_that_spells_brackets_is_not_a_link() {
    // pulldown-cmark pairs the outer brackets into a link to `1, 2], [3, 4`;
    // the renderer restores the text. A hook registered for it changes
    // nothing, and neither does one for `[[name]]` written as inline code.
    let document = "The matrix [[1, 2], [3, 4]] and `[[name]]` stay text.\n";
    let targets = ["1, 2], [3, 4", "name"];
    assert!(click(document, &targets, "[[1, 2], [3, 4]]", '3').is_empty());
    assert!(click(document, &targets, "[[name]]", 'n').is_empty());
}
