//! Headless frame helpers shared by the integration tests (egui 0.37).
//!
//! egui 0.37 renamed `Context::run` to `run_pass`, made `CentralPanel::show`
//! take a `Ui`, and `debug_assert!`s that a `FullOutput`'s texture deltas were
//! handled before it is dropped. Tests only read shapes, so these helpers
//! clear the deltas and keep the old call shapes.
#![allow(dead_code)]

use egui::scroll_area::State;
use egui::{CentralPanel, Context, FullOutput, Id, InnerResponse, RawInput, Ui, Vec2};

pub trait FrameExt {
    /// `Context::run_pass`, with the texture deltas cleared.
    fn run_frame(&self, input: RawInput, run: impl FnMut(&Context)) -> FullOutput;
    /// `Context::end_pass`, with the texture deltas cleared.
    fn end_frame(&self) -> FullOutput;
}

impl FrameExt for Context {
    fn run_frame(&self, input: RawInput, run: impl FnMut(&Context)) -> FullOutput {
        let mut out = self.run_pass(input, run);
        out.textures_delta.clear();
        out
    }

    fn end_frame(&self) -> FullOutput {
        let mut out = self.end_pass();
        out.textures_delta.clear();
        out
    }
}

pub trait PanelExt {
    /// `CentralPanel::show` on the context's root `Ui` (the 0.33 call shape).
    fn show_ctx<R>(self, ctx: &Context, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R>;
}

impl PanelExt for CentralPanel {
    fn show_ctx<R>(self, ctx: &Context, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        ctx.root_ui(|root| self.show(root, add))
    }
}

/// Store `state` with its offset replaced by `offset`.
///
/// egui 0.37 keeps `State::offset` private and has no setter; the 0.33 tests
/// wrote it directly to inject a precise scroll position (including one past
/// the content end, #140). A serde round-trip is the only way to keep that
/// precondition exact. The assertion makes a silent failure impossible.
pub fn store_offset(ctx: &Context, id: Id, state: State, offset: Vec2) {
    let mut value = serde_json::to_value(state).expect("State serializes");
    value["offset"] = serde_json::to_value(offset).expect("Vec2 serializes");
    let patched: State = serde_json::from_value(value).expect("State deserializes");
    assert_eq!(
        patched.unclamped_offset(),
        offset,
        "offset injection failed"
    );
    patched.store(ctx, id);
}

/// Whether this build's epaint lays out right-to-left text with one glyph per
/// character, as the vendored epaint with its bidi layout does (md-viewer
/// devlog 173). crates.io epaint 0.37 has no bidi layout and gives about two.
pub fn bidi_layout(ctx: &Context) -> bool {
    let text = "שלום, עולם!";
    let mut glyphs = 0;
    let _ = ctx.run_frame(RawInput::default(), |ctx| {
        let job = egui::text::LayoutJob::single_section(text.to_owned(), Default::default());
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        glyphs = galley.rows.iter().map(|row| row.glyphs.len()).sum();
    });
    glyphs == text.chars().count()
}

/// The environment variable the vendored-epaint test run sets: a test that
/// needs the bidi layout must then run, never skip.
pub const BIDI_EPAINT_VAR: &str = "MDV_BIDI_EPAINT";

/// For a test that needs the vendored epaint's bidi layout: whether to run
/// it. Without the layout it is skipped, unless `MDV_BIDI_EPAINT=1` says the
/// layout should be there, which fails the test instead (a broken patch must
/// not pass by skipping). The renderer's CI job runs the tests once more on
/// the vendored epaint with that set.
pub fn require_bidi(ctx: &Context) -> bool {
    let wanted = std::env::var(BIDI_EPAINT_VAR).is_ok_and(|value| value == "1");
    let present = bidi_layout(ctx);
    assert!(
        present || !wanted,
        "{BIDI_EPAINT_VAR}=1, but epaint has no bidi layout: is the patch applied?"
    );
    if !present {
        eprintln!("skipped: needs the vendored epaint ({BIDI_EPAINT_VAR}=1 with the epaint patch)");
    }
    present
}

/// For a test of how the renderer copes with crates.io epaint: whether this
/// build has it (no bidi layout). Skipped on the vendored epaint.
pub fn stock_epaint(ctx: &Context) -> bool {
    let stock = !bidi_layout(ctx);
    if !stock {
        eprintln!("skipped: checks crates.io epaint, which has no bidi layout");
    }
    stock
}
