# Target Metrics

- Binary size: ~50 MB Linux release build, ~23 MB as the release `.tar.gz` (includes full syntax highlighting via syntect, mermaid renderer, math rendering, image support, Wayland+X11). The snap is a ~90 MB download (measured at v0.3.6).
- Startup time: < 200ms
- Render: 60 FPS with viewport-based lazy rendering
- Platform: Linux X11 and Wayland; release builds also for Windows x86_64 and macOS arm64

## Feature Progress

- **Phase A**: Multi-window support via egui viewports - COMPLETED (now replaced by tabs)
- **Phase B**: Tab system (egui_dock) - COMPLETED
- **Phase C**: Hybrid tabs + multi-window - Future

## Planned (Open Feature Requests)

Tracked in issue #4, in this order; all three are done:

1. ~~**Search / find-all (Ctrl+F)**~~ — shipped in v0.1.4 (PR #14).
2. ~~**Table horizontal-scroll UX**~~ — wide-table overflow remains reachable through the nested `egui::ScrollArea::horizontal()` bottom scrollbar, native horizontal input, and `Shift+vertical-wheel` while the cursor hovers the table (egui's own `horizontal_scroll_modifier`; the renderer's helper for it turned out to be dead code and was removed in the egui 0.37 upgrade). The unconditional wheel-routing helper was removed because it made normal document scrolling nudge wide tables horizontally (#22); Shift is the explicit opt-in for sideways scrolling without grabbing the bottom scrollbar.
3. ~~**Resizable table columns**~~ — shipped in v0.1.5: markdown and HTML tables render through `egui_extras::TableBuilder` instead of `egui::Grid`, and the divider between two columns can be dragged (devlog 021). Since #201 and #211 columns also re-fit when the pane width changes, and a dragged column keeps its width.

Issue #4 is closed: all three of its asks are done.

Proposed next: comfortable editing (formatting shortcuts, clickable checkboxes, a coloured editor, editing in place), see `docs/EDITING_PLAN.md`.
