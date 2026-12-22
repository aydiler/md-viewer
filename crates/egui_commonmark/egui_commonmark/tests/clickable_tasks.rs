//! Task items' checkboxes take clicks with `clickable_tasks` (devlog 239):
//! the viewer reports where the clicked marker starts in the text.

use egui::{CentralPanel, Context, Event, Pos2, Rect, Role, Vec2};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

/// The checkboxes' centres, and the click taken, after a pass with `events`.
fn pass(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    text: &str,
    clickable: bool,
    events: Vec<Event>,
) -> (Vec<Pos2>, Option<usize>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 600.0))),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        CentralPanel::default().show(ui, |ui| {
            CommonMarkViewer::new()
                .clickable_tasks(clickable)
                .progressive_measure(true)
                .show_scrollable("doc", ui, cache, text);
        });
    });
    out.textures_delta.clear();
    let boxes = out
        .platform_output
        .accesskit_update
        .map(|update| {
            update
                .nodes
                .iter()
                .filter(|(_, node)| node.role() == Role::CheckBox)
                .filter_map(|(_, node)| node.bounds())
                .map(|b| Pos2::new((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0))
                .collect()
        })
        .unwrap_or_default();
    (boxes, cache.take_clicked_task())
}

fn click(at: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(at),
        Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

/// Click every checkbox in turn and give the markers reported.
fn clicked(text: &str) -> Vec<usize> {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut cache = CommonMarkCache::default();
    for _ in 0..3 {
        pass(&ctx, &mut cache, text, true, vec![]);
    }
    let (boxes, _) = pass(&ctx, &mut cache, text, true, vec![]);
    let mut taken = Vec::new();
    for at in boxes {
        pass(&ctx, &mut cache, text, true, click(at, true));
        taken.extend(pass(&ctx, &mut cache, text, true, click(at, false)).1);
    }
    taken.sort_unstable();
    taken
}

fn markers(text: &str) -> Vec<usize> {
    let mut found: Vec<usize> = ["[ ]", "[x]"]
        .iter()
        .flat_map(|marker| text.match_indices(marker).map(|(at, _)| at))
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn every_checkbox_reports_its_own_marker() {
    for text in [
        "- [ ] one\n- [x] two\n  - [ ] nested\n- plain\n",
        "1. [ ] one\n2. [x] two\n",
        "> - [ ] quoted\n> - [x] done\n",
        "- [ ] loose\n\n- [x] **bold** first\n",
        "- [ ] \u{5e9}\u{5dc}\u{5d5}\u{5dd}\n- [x] \u{5e2}\u{5d5}\u{5dc}\u{5dd}\n",
    ] {
        assert_eq!(clicked(text), markers(text), "{text:?}");
    }
}

#[test]
fn boxes_take_no_clicks_by_default() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut cache = CommonMarkCache::default();
    let text = "- [ ] one\n";
    for _ in 0..3 {
        let (boxes, _) = pass(&ctx, &mut cache, text, false, vec![]);
        assert!(boxes.is_empty());
    }
}
