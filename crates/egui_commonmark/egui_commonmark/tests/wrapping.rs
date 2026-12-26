//! Regression tests for inline-code wrapping. The renderer used to lay out a
//! long inline-code token as a single overflowing widget, which clipped or
//! overlapped surrounding text at narrow widths. See pulldown.rs
//! `inline_code_wrap_segments`.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Rect, Shape, TextStyle};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

#[derive(Debug)]
struct PaintedText {
    text: String,
    rect: Rect,
    rows: usize,
    clip_rect: Rect,
    underlined: bool,
}

fn collect_painted_text(shape: &Shape, clip_rect: Rect, painted: &mut Vec<PaintedText>) {
    // Text can be emitted directly or nested in a grouped Shape::Vec.
    match shape {
        Shape::Text(text) => painted.push(PaintedText {
            text: text.galley.job.text.clone(),
            rect: text.galley.rect.translate(text.pos.to_vec2()),
            rows: text.galley.rows.len(),
            clip_rect,
            underlined: text
                .galley
                .job
                .sections
                .iter()
                .any(|section| section.format.underline.width > 0.0),
        }),
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_painted_text(shape, clip_rect, painted);
            }
        }
        _ => {}
    }
}

fn render_geometry(markdown: &str, width: f32) -> (Rect, f32, Vec<PaintedText>) {
    render_geometry_with_hooks(markdown, width, &[])
}

fn render_geometry_with_hooks(
    markdown: &str,
    width: f32,
    hooks: &[&str],
) -> (Rect, f32, Vec<PaintedText>) {
    render_geometry_with_body_size(markdown, width, hooks, None)
}

/// `render_frontmatter` gates both parsing and rendering of a `---` block, so a
/// frontmatter test that leaves it off silently measures an ordinary paragraph
/// instead of the key/value table.
///
/// `ui_width` and `content_width` are separate on purpose. The renderer's
/// bootstrap pass and its slice pass do not have the same ambient width, and
/// they must agree on block heights — so a frontmatter block's geometry has to
/// be a function of `content_width` alone. Coupling the two, as the other
/// helpers do, cannot express that and would have missed #167.
fn render_geometry_frontmatter(
    markdown: &str,
    ui_width: f32,
    content_width: f32,
) -> (Rect, f32, Vec<PaintedText>) {
    render_geometry_inner(markdown, ui_width, content_width, &[], None, true)
}

fn render_geometry_with_body_size(
    markdown: &str,
    width: f32,
    hooks: &[&str],
    body_size: Option<f32>,
) -> (Rect, f32, Vec<PaintedText>) {
    render_geometry_inner(markdown, width, width, hooks, body_size, false)
}

fn render_geometry_inner(
    markdown: &str,
    ui_width: f32,
    content_width: f32,
    hooks: &[&str],
    body_size: Option<f32>,
    frontmatter: bool,
) -> (Rect, f32, Vec<PaintedText>) {
    let ctx = Context::default();
    if let Some(size) = body_size {
        let mut style = (*ctx.global_style()).clone();
        style
            .text_styles
            .insert(TextStyle::Body, egui::FontId::proportional(size));
        ctx.set_global_style(style);
    }
    let mut cache = CommonMarkCache::default();
    for hook in hooks {
        cache.add_link_hook(*hook);
    }
    let mut body_rect = Rect::NOTHING;
    let mut painted = Vec::new();

    // Two passes let egui settle font/layout caches before geometry is asserted.
    // The pass gets a real screen rect: without one egui falls back to a
    // 10000-wide pane, and the centered reading column would center within
    // that instead of the width these assertions reason about.
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ui_width, 3600.0));
    for pass in 0..2 {
        ctx.begin_pass(egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        });
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            let response = CommonMarkViewer::new()
                .default_width(Some(content_width as usize))
                .table_max_width(Some(content_width as usize))
                .line_height(1.5)
                .render_frontmatter(frontmatter)
                .show(ui, &mut cache, markdown);
            body_rect = response.response.rect;
        });
        let output = ctx.end_frame();

        // Only final-pass positions represent the settled layout.
        if pass == 1 {
            for clipped in output.shapes {
                collect_painted_text(&clipped.shape, clipped.clip_rect, &mut painted);
            }
        }
    }

    let body_id = TextStyle::Body.resolve(&ctx.global_style());
    let row_height = ctx.fonts_mut(|fonts| fonts.row_height(&body_id));
    (body_rect, row_height, painted)
}

#[test]
fn fitted_columns_do_not_split_short_header_words() {
    let markdown = concat!(
        "| Name | Description | Allowed Types | Required | Games |\n",
        "|---|---|---|---|---|\n",
        "| core | For a mission instance with a deliberately long description | Instances | No | DL |",
    );
    let (_, _, painted) = render_geometry_with_body_size(markdown, 460.0, &[], Some(16.0));
    let required = painted
        .iter()
        .find(|entry| entry.text == "Required")
        .unwrap_or_else(|| panic!("missing Required header: {painted:#?}"));

    assert_eq!(
        required.rows, 1,
        "short header word was split: {required:?}"
    );
}

#[test]
fn fitted_columns_do_not_split_short_inline_code() {
    // A short identifier in a narrow body column used to be cut mid-word
    // (`budget_` / `mb`): only header words set a column's minimum width.
    let markdown = concat!(
        "| Key | Notes |\n",
        "|---|---|\n",
        "| `budget_mb` | A deliberately long note that wants all of the width there is and then some more of it |\n",
        "| `lod_bias` | Another long note that keeps asking the fitter for more width than the table has |",
    );
    let (_, _, painted) = render_geometry_with_body_size(markdown, 400.0, &[], Some(16.0));
    for token in ["budget_mb", "lod_bias"] {
        let code = painted
            .iter()
            .find(|entry| entry.text == token)
            .unwrap_or_else(|| panic!("missing {token}: {painted:#?}"));
        assert_eq!(code.rows, 1, "short inline code was split: {code:?}");
    }
}

#[test]
fn fitted_markdown_cells_keep_visible_horizontal_padding() {
    let markdown = concat!(
        "| Owner | Mitigation |\n",
        "|---|---|\n",
        "| preserve the final visual rendering | clamp the bias during processing |\n",
    );
    let (_, _, painted) = render_geometry(markdown, 308.0);
    let left = painted
        .iter()
        .find(|entry| entry.text == "preserve the final visual rendering")
        .unwrap();
    let right = painted
        .iter()
        .find(|entry| entry.text == "clamp the bias during processing")
        .unwrap();
    let gap = right.rect.left() - left.rect.right();

    assert!(
        gap >= 8.0,
        "adjacent cell text gap was only {gap}: {painted:#?}"
    );
}

#[test]
fn markdown_table_uses_height_aware_column_widths() {
    // No key is so long that it takes room to stay whole (devlog 261).
    let markdown = "| Key | Description |\n|---|---|\n| A | ALPHA long prose that wraps over several lines and benefits from extra width in this column |\n| Two | BETA another differently sized explanation that should determine the actual row maximum |";
    let (body, _, painted) = render_geometry(markdown, 360.0);
    let alpha = painted
        .iter()
        .find(|entry| entry.text.contains("ALPHA"))
        .unwrap();

    assert!(
        body.height() < 165.0,
        "height-aware layout was not applied: {body:?}"
    );
    // The unwrapped prose is far wider than the column, so a budget that
    // reached the description column wraps it around 279pt here (embedded
    // fonts make that deterministic); a natural-width column would clip
    // near ~150. The pane is the real screen rect (see render_geometry_inner),
    // so the budget is a few points under the value the old fallback-pane
    // env produced.
    assert!(
        alpha.clip_rect.width() > 270.0,
        "description column did not receive the spare width: {alpha:?}"
    );
}

#[test]
fn html_table_uses_height_aware_column_widths() {
    // No key is so long that it takes room to stay whole (devlog 279).
    let markdown = "<table><tr><th>Key</th><th>Description</th></tr><tr><td>A</td><td>ALPHA long prose that wraps over several lines and benefits from extra width in this column</td></tr><tr><td>Two</td><td>BETA another differently sized explanation that should determine the actual row maximum</td></tr></table>";
    let (body, _, painted) = render_geometry(markdown, 360.0);
    let alpha = painted
        .iter()
        .find(|entry| entry.text.contains("ALPHA"))
        .unwrap();

    assert!(
        body.height() < 165.0,
        "height-aware layout was not applied: {body:?}"
    );
    assert!(
        alpha.clip_rect.width() > 280.0,
        "description column did not receive the spare width: {alpha:?}"
    );
}

#[test]
fn dense_markdown_table_uses_bounded_scrollable_width_for_wrapping() {
    let markdown = concat!(
        "| Identifier | Owner | Status | Required | Description |\n",
        "|---|---|---|---|---|\n",
        "| A | me | ready | yes | DENSE_MARKDOWN a long explanation that should use bounded horizontal overflow instead of becoming an unnecessarily tall narrow column |",
    );
    let (body, _, painted) = render_geometry(markdown, 380.0);
    let description = painted
        .iter()
        .find(|entry| entry.text.contains("DENSE_MARKDOWN"))
        .unwrap();

    // Without Phase 2 the description column stays at its 82 px word floor
    // (~74 px of text) and wraps to ~16 rows. The knee rule picks the first
    // overflow step that reaches 90% of the best height reduction: with egui
    // 0.37's pixel-snapped 20 px rows that is +64 px (row_max_total 346 →
    // 166, the target being exactly 166): a 146 px column, 138 px of text,
    // 7 rows. With 0.33's 19.5 px rows +64 fell 2 px short and +96 won
    // (163 px of text, 6 rows).
    assert!(description.rect.width() > 130.0, "{description:?}");
    assert!(description.rows <= 7, "{description:?}");
    // ~16 rows (~340 px) without Phase 2; 183 px with the 7-row knee choice.
    assert!(body.height() < 200.0, "{body:?}");
}

#[test]
fn dense_html_table_uses_bounded_scrollable_width_for_wrapping() {
    let markdown = concat!(
        "<table><tr><th>Identifier</th><th>Owner</th><th>Status</th><th>Required</th><th>Description</th></tr>",
        "<tr><td>A</td><td>me</td><td>ready</td><td>yes</td><td>DENSE_HTML a long explanation that should use bounded horizontal overflow instead of becoming an unnecessarily tall narrow column</td></tr></table>",
    );
    let (body, _, painted) = render_geometry(markdown, 380.0);
    let description = painted
        .iter()
        .find(|entry| entry.text.contains("DENSE_HTML"))
        .unwrap();

    assert!(description.rect.width() > 110.0, "{description:?}");
    assert!(description.rows <= 7, "{description:?}");
    assert!(body.height() < 215.0, "{body:?}");
}

fn render(markdown: &str, width: f32) -> (Rect, f32) {
    let (body_rect, row_height, _) = render_geometry(markdown, width);
    (body_rect, row_height)
}

fn text_rect(painted: &[PaintedText], marker: &str) -> Rect {
    painted
        .iter()
        .find(|entry| entry.text.contains(marker))
        .unwrap_or_else(|| panic!("missing painted marker {marker:?}: {painted:#?}"))
        .rect
}

fn assert_text_fully_visible(painted: &[PaintedText], marker: &str) {
    let entry = painted
        .iter()
        .find(|entry| entry.text.contains(marker))
        .unwrap_or_else(|| panic!("missing painted marker {marker:?}: {painted:#?}"));
    let tolerance = 0.5;
    assert!(
        entry.rect.left() >= entry.clip_rect.left() - tolerance
            && entry.rect.right() <= entry.clip_rect.right() + tolerance
            && entry.rect.top() >= entry.clip_rect.top() - tolerance
            && entry.rect.bottom() <= entry.clip_rect.bottom() + tolerance,
        "marker {marker:?} is clipped: entry={entry:?}"
    );
}

fn assert_vertical_order(painted: &[PaintedText], markers: &[&str]) {
    // Strict top-to-bottom order detects same-row overlap at either block edge.
    for pair in markers.windows(2) {
        let upper = text_rect(painted, pair[0]);
        let lower = text_rect(painted, pair[1]);
        assert!(
            upper.bottom() <= lower.top(),
            "expected {:?} above {:?}, got upper={upper:?} lower={lower:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn short_inline_code_stays_on_one_row() {
    let (rect, row_height) = render("prefix `short-code` suffix", 540.0);
    assert!(
        rect.height() <= row_height * 1.5,
        "short inline code wrapped unexpectedly: rect={rect:?} row_height={row_height}"
    );
}

#[test]
fn path_like_inline_code_wraps() {
    let md = "`10-19 Infrastructure Core/10-Architecture/10-K3s-Plex-Legacy/10-Ansible-K3s-Plex/10.25-Ansible-K3s-Plex-Runbooks.md`";
    let (rect, row_height) = render(md, 540.0);
    assert!(
        rect.height() > row_height * 1.5,
        "path-like inline code did not wrap: rect={rect:?} row_height={row_height}"
    );
}

#[test]
fn unbreakable_long_inline_code_wraps() {
    let md = format!("`{}`", "A".repeat(180));
    let (rect, row_height) = render(&md, 540.0);
    assert!(
        rect.height() > row_height * 1.5,
        "unbroken long inline code did not wrap: rect={rect:?} row_height={row_height}"
    );
}

#[test]
fn long_inline_code_path_keeps_clickable_link_styling_after_wrapping() {
    let path = "github/research/github50/docs/AMIHUD_HT8D_BASELINE_ERROR_RETROSPECTIVE.md";
    let markdown = format!("Trigger: `{path}`");
    let (_, _, painted) = render_geometry_with_hooks(&markdown, 540.0, &[path]);
    let linked_text: String = painted
        .iter()
        .filter(|entry| entry.underlined)
        .map(|entry| entry.text.as_str())
        .collect();

    assert_eq!(linked_text, path, "painted text: {painted:#?}");
}

#[test]
fn long_markdown_table_text_wraps_and_expands_its_row() {
    let prose = "WRAPPED_MARKDOWN_CELL ".repeat(18);
    let markdown =
        format!("| Key | Description |\n|---|---|\n| signal | {prose} |\n\nAFTER_MARKDOWN_TABLE");
    let (_, row_height, painted) = render_geometry(&markdown, 360.0);
    let cell = text_rect(&painted, "WRAPPED_MARKDOWN_CELL");
    let after = text_rect(&painted, "AFTER_MARKDOWN_TABLE");

    assert!(
        cell.height() > row_height * 1.5,
        "cell did not wrap: {cell:?}"
    );
    assert!(
        cell.bottom() <= after.top(),
        "wrapped row clipped/overlapped: {cell:?} {after:?}"
    );
}

#[test]
fn long_html_table_text_wraps_and_expands_its_row() {
    let prose = "WRAPPED_HTML_CELL ".repeat(18);
    let markdown = format!(
        "<table><tr><th>Key</th><th>Description</th></tr><tr><td>signal</td><td>{prose}</td></tr></table>\n\nAFTER_HTML_TABLE"
    );
    let (_, row_height, painted) = render_geometry(&markdown, 360.0);
    let cell = text_rect(&painted, "WRAPPED_HTML_CELL");
    let after = text_rect(&painted, "AFTER_HTML_TABLE");

    assert!(
        cell.height() > row_height * 1.5,
        "cell did not wrap: {cell:?}"
    );
    assert!(
        cell.bottom() <= after.top(),
        "wrapped row clipped/overlapped: {cell:?} {after:?}"
    );
}

fn table_cell_height_after_widths(markdown: &str, widths: &[f32], marker: &str) -> Vec<f32> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let mut heights = Vec::new();

    for &width in widths {
        // Render twice at each width so the assertion observes settled egui
        // table state rather than the frame that invalidated it.
        for pass in 0..2 {
            ctx.begin_pass(Default::default());
            egui::CentralPanel::default().show_ctx(&ctx, |ui| {
                ui.set_width(width);
                CommonMarkViewer::new()
                    .default_width(Some(width as usize))
                    .table_max_width(Some(width as usize))
                    .show(ui, &mut cache, markdown);
            });
            let output = ctx.end_frame();
            if pass == 1 {
                let mut painted = Vec::new();
                for clipped in output.shapes {
                    collect_painted_text(&clipped.shape, clipped.clip_rect, &mut painted);
                }
                heights.push(text_rect(&painted, marker).height());
            }
        }
    }
    heights
}

#[test]
fn markdown_table_reflows_after_panel_width_changes() {
    let prose = "MARKDOWN_REFLOW_CELL ".repeat(16);
    let markdown = format!("| Key | Description |\n|---|---|\n| signal | {prose} |");
    let heights =
        table_cell_height_after_widths(&markdown, &[220.0, 560.0, 180.0], "MARKDOWN_REFLOW_CELL");

    // Responsive table policy: widening the panel expands the column, reflowing
    // prose into fewer rows (lower height); narrowing the panel wraps into more rows.
    assert!(
        heights[1] < heights[0],
        "widen must reflow text into fewer lines: {} vs {}",
        heights[1],
        heights[0]
    );
    assert!(
        heights[2] > heights[1],
        "narrow must reflow text into more lines: {} vs {}",
        heights[2],
        heights[1]
    );
}

#[test]
fn html_table_reflows_after_panel_width_changes() {
    let prose = "HTML_REFLOW_CELL ".repeat(16);
    let markdown = format!(
        "<table><tr><th>Key</th><th>Description</th></tr><tr><td>signal</td><td>{prose}</td></tr></table>"
    );
    let heights =
        table_cell_height_after_widths(&markdown, &[220.0, 560.0, 180.0], "HTML_REFLOW_CELL");

    // Responsive table policy: widening the panel expands the column and reduces height.
    assert!(
        heights[1] < heights[0],
        "widen must reflow text into fewer lines: {} vs {}",
        heights[1],
        heights[0]
    );
    assert!(
        heights[2] > heights[1],
        "narrow must reflow text into more lines: {} vs {}",
        heights[2],
        heights[1]
    );
}

const FRONTMATTER_FIXTURE: &str = "\
---
title: Short
abstract: A deliberately long single value that has to go somewhere when the column is narrower than the text
---

AFTER_FRONTMATTER";

#[test]
fn frontmatter_geometry_ignores_ambient_width() {
    // The invariant #167 broke. The bootstrap pass that records `split_points`
    // and the slice pass that paints do not share an ambient width, so a
    // frontmatter block whose height depends on it is recorded at one height
    // and painted at another — which collapses slice selection and blanks
    // every block below. Holding `content_width` fixed while varying the
    // ambient width must therefore produce identical geometry.
    // 400 px of content column forces the value to wrap. At 700 it very nearly
    // fits on one line, which would satisfy the height assertion trivially and
    // test nothing — the `rows > 1` guard below exists to catch exactly that.
    let wide = render_geometry_frontmatter(FRONTMATTER_FIXTURE, 1400.0, 400.0);
    let narrow = render_geometry_frontmatter(FRONTMATTER_FIXTURE, 800.0, 400.0);

    // Guard the guard twice over: the table must actually have been rendered,
    // and the value must actually have been long enough to wrap. Without the
    // first, a disabled option turns this into a test of ordinary paragraphs;
    // without the second, a short value satisfies it trivially.
    for (label, (_, _, painted)) in [("wide", &wide), ("narrow", &narrow)] {
        assert!(
            painted.iter().any(|t| t.text.contains("abstract")),
            "{label}: frontmatter table was not rendered; the test would prove nothing"
        );
    }

    let block_bottom = |painted: &[PaintedText]| -> f32 {
        painted
            .iter()
            .filter(|t| t.text.contains("deliberately") || t.text.contains("narrower"))
            .map(|t| t.rect.bottom())
            .fold(f32::MIN, f32::max)
    };
    let wide_bottom = block_bottom(&wide.2);
    let narrow_bottom = block_bottom(&narrow.2);
    assert!(
        wide_bottom > f32::MIN && narrow_bottom > f32::MIN,
        "the long value was not painted in one of the two passes"
    );
    assert!(
        (wide_bottom - narrow_bottom).abs() < 1.0,
        "frontmatter block height depends on ambient width: \
{wide_bottom} at ui=1400 vs {narrow_bottom} at ui=800 (content_width fixed at 400)"
    );

    // And the block must still be honest about its own content: wrapped across
    // rows, inside its clip rect, and complete rather than truncated.
    let value_rows: Vec<_> = narrow
        .2
        .iter()
        .filter(|t| t.text.contains("deliberately") || t.text.contains("narrower"))
        .collect();
    let rows: usize = value_rows.iter().map(|t| t.rows).max().unwrap_or(1);
    assert!(rows > 1, "value should wrap across rows, got {rows}");
    for t in &value_rows {
        assert!(
            t.rect.right() <= t.clip_rect.right() + 0.5,
            "value is clipped rather than wrapped: {t:#?}"
        );
    }
    let joined: String = value_rows.iter().map(|t| t.text.as_str()).collect();
    assert!(
        joined.contains("narrower than the text"),
        "value was truncated: {joined:?}"
    );
}

#[test]
fn frontmatter_block_stays_within_the_content_column() {
    // The second half of #128, and the part the original report missed: an
    // unbounded value grows the grid column past the frame, which widens the
    // content column for the *whole document*, so the prose of every later
    // block is clipped too. The block must not exceed `content_width`.
    // 400, not 700: at 700 the value nearly fits on one line, so an unbounded
    // column barely overshoots and the assertion passes on a broken build.
    const CONTENT: f32 = 400.0;
    const UI_WIDTH: f32 = 1400.0;
    let (_, _, painted) = render_geometry_frontmatter(FRONTMATTER_FIXTURE, UI_WIDTH, CONTENT);

    assert!(
        painted.iter().any(|t| t.text.contains("abstract")),
        "frontmatter table was not rendered; the test would prove nothing"
    );
    // The reading column is centered in the pane, so containment is measured
    // against the column's own right edge, not the pane's left edge.
    let column_right = (UI_WIDTH + CONTENT) / 2.0;
    let after = painted
        .iter()
        .find(|t| t.text.contains("AFTER_FRONTMATTER"))
        .expect("the block after the frontmatter was not painted");
    assert!(
        after.rect.right() <= column_right + 1.0,
        "content after the frontmatter exceeds the content column: {} > {column_right}",
        after.rect.right()
    );
    for t in painted.iter().filter(|t| t.text.contains("deliberately")) {
        assert!(
            t.rect.right() <= column_right + 1.0,
            "frontmatter value exceeds the content column: {} > {column_right}",
            t.rect.right()
        );
    }
}

#[test]
fn markdown_table_wraps_multiple_links_inside_their_cell() {
    let markdown = "\
| Signal | Reports |
|---|---|
| selected | [REPORT_IF](https://example.test/if) / [REPORT_IH](https://example.test/ih) / [REPORT_IC](https://example.test/ic) / [REPORT_IM](https://example.test/im) |

AFTER_LINK_TABLE";
    let (_, _, painted) = render_geometry(markdown, 280.0);

    for marker in ["REPORT_IF", "REPORT_IH", "REPORT_IC", "REPORT_IM"] {
        assert_text_fully_visible(&painted, marker);
    }
    let link_tops: std::collections::BTreeSet<_> = painted
        .iter()
        .filter(|entry| entry.underlined && entry.text.starts_with("REPORT_"))
        .map(|entry| entry.rect.top().round() as i32)
        .collect();
    assert!(link_tops.len() > 1, "links did not wrap: {painted:#?}");
    assert_vertical_order(&painted, &["REPORT_IM", "AFTER_LINK_TABLE"]);
}

#[test]
fn markdown_table_wraps_mixed_prose_and_inline_code_without_clipping() {
    let markdown = "\
| Field | Requirement |
|---|---|
| `raw_formula` | 实际研究的原始公式；不得只保存名称、摘要或 `hash`；仅 `formula_status=unclear` 时可为空，并须说明缺失原因 |

AFTER_MIXED_TABLE";
    // Wide enough that the table does not scroll sideways.
    let (_, _, painted) = render_geometry(markdown, 360.0);

    for marker in ["raw_formula", "hash", "formula_status=unclear"] {
        assert_text_fully_visible(&painted, marker);
    }
    assert_vertical_order(&painted, &["formula_status=unclear", "AFTER_MIXED_TABLE"]);
}

#[test]
fn selected_family_style_table_has_no_vertically_clipped_text() {
    let table = "\
| a | b | c | d | e | f | g | h | i | j | k | l | m |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 1 | `ccofi_anchor_queue_alignment` | snapshot5_cross20_broad10 | 0.026103 | 0.535295 | 0.464705 | 0.940817 | +0.000075270 ([+0.000034283, +0.000116016]) | +0.000033623 | +0.000151384 | 0.131561 | 0.074240/0.009615/0.192383 | [IF](if) / [IH](ih) / [IC](ic) / [IM](im) |";
    let (_, _, painted) = render_geometry(table, 640.0);
    let clipped: Vec<_> = painted
        .iter()
        .filter(|entry| {
            entry.rect.top() < entry.clip_rect.top() - 0.5
                || entry.rect.bottom() > entry.clip_rect.bottom() + 0.5
        })
        .collect();
    assert!(clipped.is_empty(), "{clipped:#?}");
}

#[test]
#[cfg(feature = "math")]
fn markdown_table_wraps_text_around_inline_math_without_clipping() {
    let markdown = "\
| Field | Requirement |
|---|---|
| value | PREFIX_MATH_TEXT with enough words to use the first line $\\frac{a+b}{c+d}$ TAIL_AFTER_MATH |

AFTER_MATH_TABLE";
    let (_, _, painted) = render_geometry(markdown, 300.0);

    assert_text_fully_visible(&painted, "TAIL_AFTER_MATH");
    assert_vertical_order(&painted, &["TAIL_AFTER_MATH", "AFTER_MATH_TABLE"]);
}

// ---------------------------------------------------------------------------
// Nested-list regression coverage (devlog/027).
//
// Pre-fix bugs:
//   1. `delayed_events_list_item` stopped at the first `TagEnd::Item`, leaking
//      outer-item events back to the outer `show()` loop when an item
//      contained a nested sub-list. The outer loop would eventually call
//      `List::start_item` with an empty stack → `unreachable!()` panic.
//   2. `show_scrollable`'s `sc.events` was parsed without the math option
//      while `show()`'s `cache.cached_events` was parsed with the math
//      option enabled at compile time. The split-point indices diverged from
//      the events Vec actually used by the viewport-skip path, so iteration
//      jumped to an unrelated event — often `Tag::Item` — and panicked the
//      same way.
//   3. Split points were added at every block-end, including ones inside
//      lists / tables / blockquotes — even with bugs 1 & 2 fixed this could
//      land iteration mid-container in the future.
//
// These tests exercise the show() and show_scrollable() paths with
// nested-list markdown. On pre-fix code each reproduced the panic.

fn nested_list_md() -> &'static str {
    "\
- outer-1 has some text
  - inner-1a
  - inner-1b
- outer-2 also has text
  - inner-2a
- outer-3 final item

Trailing paragraph with $0.02 markers and $env_var math-like content.
"
}

#[test]
fn nested_list_renders_via_show() {
    let (rect, row_height) = render(nested_list_md(), 540.0);
    assert!(
        rect.height() > row_height,
        "nested list rendered with zero height: rect={rect:?} row_height={row_height}"
    );
}

fn render_scrollable(
    markdown: &str,
    width: f32,
    height: f32,
    scroll_offset: Option<f32>,
) -> egui::Rect {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let mut inner_rect = egui::Rect::NOTHING;
    for pass in 0..3 {
        ctx.begin_pass(Default::default());
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            ui.set_width(width);
            ui.set_height(height);
            let pending = if pass == 1 { scroll_offset } else { None };
            let out = CommonMarkViewer::new()
                .pending_scroll_offset(pending)
                .show_scrollable("scrollable_test", ui, &mut cache, markdown);
            inner_rect = out.inner_rect;
        });
        let _ = ctx.end_frame();
    }
    inner_rect
}

#[test]
fn nested_list_does_not_panic_in_show_scrollable() {
    // Three passes: bootstrap, jump via `pending_scroll_offset`, then settle.
    // Forces the viewport-clipped branch to pick a split-point landing near
    // the nested list — pre-fix this reproduced the SIGABRT seen on T470.
    let rect = render_scrollable(nested_list_md(), 540.0, 200.0, Some(80.0));
    assert!(
        rect.height() > 0.0,
        "show_scrollable produced empty content rect: {rect:?}"
    );
}

#[test]
fn deep_scroll_keeps_content_extent_and_paints_visible_text() {
    let mut markdown = (0..80)
        .map(|index| {
            format!("## Section {index}\n\nParagraph {index} with enough text to render.\n\n")
        })
        .collect::<String>();
    markdown.push_str("| Signal | Type | Result | Notes |\n|---|---|---|---|\n");
    for index in 0..80 {
        markdown.push_str(&format!(
            "| signal_{index} | generated | {index}.123 | a long table-cell note for row {index} |\n"
        ));
    }
    markdown.extend((80..400).map(|index| {
        format!("## Section {index}\n\nParagraph {index} with enough text to render.\n\n")
    }));
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let mut initial_content_height = 0.0;
    let mut viewport_content_heights = Vec::new();
    let mut viewport_visible_text = Vec::new();
    let offsets = [0.05, 0.20, 0.45, 0.70, 0.90, 0.60, 0.30, 0.10];

    for pass in 0..=offsets.len() {
        ctx.begin_pass(Default::default());
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            ui.set_width(540.0);
            ui.set_height(220.0);
            let out = CommonMarkViewer::new().show_scrollable(
                "deep_scroll_extent",
                ui,
                &mut cache,
                &markdown,
            );
            if pass == 0 {
                initial_content_height = out.content_size.y;
            } else {
                viewport_content_heights.push(out.content_size.y);
            }
            if let Some(fraction) = offsets.get(pass) {
                common::store_offset(
                    ui.ctx(),
                    out.id,
                    out.state,
                    egui::vec2(0.0, initial_content_height * fraction),
                );
            }
        });
        let output = ctx.end_frame();

        if pass > 0 {
            let mut visible_text = 0;
            for clipped in output.shapes {
                let mut painted = Vec::new();
                collect_painted_text(&clipped.shape, clipped.clip_rect, &mut painted);
                visible_text += painted
                    .iter()
                    .filter(|text| text.rect.intersects(clipped.clip_rect))
                    .count();
            }
            viewport_visible_text.push(visible_text);
        }
    }

    for (index, content_height) in viewport_content_heights.iter().enumerate() {
        let extent_drift = (content_height - initial_content_height).abs();
        // The extent is dominated by the bootstrap's `page_size`, but a slice is
        // laid out live and its trailing block can settle a few pixels past that
        // measurement, so the total is not bit-stable. The bound stays tight
        // enough to catch a slice laying out at the wrong column or overflowing
        // its rect, which moved this by thousands of pixels.
        assert!(
            extent_drift <= 32.0,
            "viewport {index} changed document height by {extent_drift}px: initial={initial_content_height}, settled={content_height}"
        );
    }
    for (index, visible_text) in viewport_visible_text.iter().enumerate() {
        assert!(
            *visible_text > 0,
            "viewport {index} painted no visible text"
        );
    }
}

#[test]
fn deeply_nested_list_renders() {
    let md = "\
- L1
  - L2
    - L3 first
    - L3 second
  - L2 second
- L1 second
";
    let (rect, _) = render(md, 540.0);
    assert!(
        rect.height() > 0.0,
        "deeply nested list rect was empty: {rect:?}"
    );
    let rect2 = render_scrollable(md, 540.0, 200.0, None);
    assert!(
        rect2.height() > 0.0,
        "deeply nested via scrollable empty: {rect2:?}"
    );
}

#[test]
fn list_code_block_uses_separate_rows() {
    let markdown = "- ISSUE44_BEFORE\n  ```sh\n  ISSUE44_CODE\n  ```\n  ISSUE44_AFTER";
    let (_, _, painted) = render_geometry(markdown, 540.0);

    // The issue #44 block and trailing text must each occupy later rows.
    assert_vertical_order(
        &painted,
        &["ISSUE44_BEFORE", "ISSUE44_CODE", "ISSUE44_AFTER"],
    );
}

#[test]
fn ordered_list_code_block_uses_separate_rows() {
    let markdown = "1. ORDERED_BEFORE\n   ```text\n   ORDERED_CODE\n   ```\n   ORDERED_AFTER";
    let (_, _, painted) = render_geometry(markdown, 540.0);

    // Ordered-list markers use the same list runtime state as bullets.
    assert_vertical_order(
        &painted,
        &["ORDERED_BEFORE", "ORDERED_CODE", "ORDERED_AFTER"],
    );
}

#[test]
fn code_only_list_item_renders_without_overlap_or_panic() {
    let markdown = "- ```text\n  CODE_ONLY_MARKER\n  ```";
    let (_, _, painted) = render_geometry(markdown, 540.0);

    // Successful rendering and a visible marker cover the no-panic contract.
    let code = text_rect(&painted, "CODE_ONLY_MARKER");
    assert!(
        code.is_positive(),
        "code-only block has no painted area: {code:?}"
    );
}

#[test]
fn multiple_code_blocks_in_one_item_keep_row_order() {
    let markdown = "- MULTI_BEFORE\n  ```text\n  MULTI_CODE_ONE\n  ```\n  MULTI_BETWEEN\n  ```text\n  MULTI_CODE_TWO\n  ```\n  MULTI_AFTER";
    let (_, _, painted) = render_geometry(markdown, 540.0);

    // Each block has independent before/after boundaries inside one item.
    assert_vertical_order(
        &painted,
        &[
            "MULTI_BEFORE",
            "MULTI_CODE_ONE",
            "MULTI_BETWEEN",
            "MULTI_CODE_TWO",
            "MULTI_AFTER",
        ],
    );
}

#[test]
fn nested_list_code_blocks_keep_order_and_deeper_indentation() {
    let markdown = "- OUTER_BEFORE\n  ```text\n  OUTER_CODE\n  ```\n  - NESTED_BEFORE\n    ```text\n    NESTED_CODE\n    ```\n    NESTED_AFTER\n- OUTER_AFTER";
    let (_, _, painted) = render_geometry(markdown, 540.0);

    // Nested list processing must remain balanced and vertically ordered.
    assert_vertical_order(
        &painted,
        &[
            "OUTER_BEFORE",
            "OUTER_CODE",
            "NESTED_BEFORE",
            "NESTED_CODE",
            "NESTED_AFTER",
            "OUTER_AFTER",
        ],
    );

    let outer_code = text_rect(&painted, "OUTER_CODE");
    let nested_code = text_rect(&painted, "NESTED_CODE");
    assert!(
        nested_code.left() > outer_code.left(),
        "nested code lost list indentation: outer={outer_code:?} nested={nested_code:?}"
    );
}

#[test]
fn top_level_code_block_layout_remains_separate() {
    let markdown = "TOP_BEFORE\n\n```text\nTOP_CODE\n```\n\nTOP_AFTER";
    let (_, _, painted) = render_geometry(markdown, 540.0);

    // This control is already green before the fix and protects the list-only gate.
    assert_vertical_order(&painted, &["TOP_BEFORE", "TOP_CODE", "TOP_AFTER"]);
}

/// #209: a bare URL in prose renders as a link (underlined), its trailing
/// sentence punctuation does not, and a URL that pulldown-cmark splits into
/// several text events (at `_` and `(`) is still linked as one piece.
#[test]
fn bare_urls_in_prose_render_as_links() {
    let markdown = "See https://example.com/a. Also https://en.wikipedia.org/wiki/Foo_(bar) and `https://code.example.com` here.";
    let (_, _, painted) = render_geometry(markdown, 900.0);
    let linked: Vec<&str> = painted
        .iter()
        .filter(|entry| entry.underlined)
        .map(|entry| entry.text.as_str())
        .collect();

    assert_eq!(
        linked,
        vec![
            "https://example.com/a",
            "https://en.wikipedia.org/wiki/Foo_(bar)"
        ],
        "painted text: {painted:#?}"
    );
}

/// Plain email addresses become `mailto:` links like bare URLs do; one inside
/// inline code stays literal.
#[test]
fn email_addresses_in_prose_render_as_links() {
    let markdown = "Mail first.last@example.com. Not `code@example.com` though.";
    let (_, _, painted) = render_geometry(markdown, 900.0);
    let linked: Vec<&str> = painted
        .iter()
        .filter(|entry| entry.underlined)
        .map(|entry| entry.text.as_str())
        .collect();

    assert_eq!(
        linked,
        vec!["first.last@example.com"],
        "painted text: {painted:#?}"
    );
}

/// Links inside a heading, explicit or bare URL, are drawn inline with the
/// heading text: on the same row, between their neighbours, at heading size.
/// Before, the link was painted where the cursor stood mid-heading, in body
/// size and on top of the following words.
#[test]
fn links_in_headings_render_inline_with_the_heading_text() {
    let markdown = "## See [the docs](https://example.com/docs) for more\n\n## Visit https://example.com/bare today\n";
    let (_, _, painted) = render_geometry(markdown, 900.0);
    let find = |needle: &str| {
        painted
            .iter()
            .find(|entry| entry.text == needle)
            .unwrap_or_else(|| panic!("{needle:?} not painted: {painted:#?}"))
    };

    let linked: Vec<&str> = painted
        .iter()
        .filter(|entry| entry.underlined)
        .map(|entry| entry.text.as_str())
        .collect();
    assert_eq!(
        linked,
        vec!["the docs", "https://example.com/bare"],
        "painted text: {painted:#?}"
    );

    for (before, link, after) in [
        ("See ", "the docs", " for more"),
        ("Visit ", "https://example.com/bare", " today"),
    ] {
        let (before, link, after) = (find(before), find(link), find(after));
        assert!(
            (link.rect.center().y - before.rect.center().y).abs() < 2.0
                && (after.rect.center().y - link.rect.center().y).abs() < 2.0,
            "link not on the heading's row: {before:?} {link:?} {after:?}"
        );
        // On a wrapped row each label's galley starts at the row's left edge
        // and carries the preceding fragments as leading offset, so the
        // flow order shows in the right edges.
        assert!(
            before.rect.right() < link.rect.right() && link.rect.right() < after.rect.right(),
            "link not between its neighbours: {before:?} {link:?} {after:?}"
        );
        assert!(
            (link.rect.height() - before.rect.height()).abs() < 2.0,
            "link not at heading size: {before:?} {link:?}"
        );
    }
}

/// URLs inside code blocks and existing Markdown links keep their
/// current rendering: no second link is opened inside them.
#[test]
fn bare_urls_are_not_linked_inside_code_or_existing_links() {
    let markdown = "[label https://x.example.com](https://dest.example.com)\n\n```\nhttps://block.example.com\n```\n";
    let (_, _, painted) = render_geometry(markdown, 900.0);
    let linked: Vec<&str> = painted
        .iter()
        .filter(|entry| entry.underlined)
        .map(|entry| entry.text.as_str())
        .collect();

    assert_eq!(
        linked,
        vec!["label https://x.example.com"],
        "painted text: {painted:#?}"
    );
}
