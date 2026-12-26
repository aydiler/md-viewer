# Contributing

Bug reports and pull requests are welcome. For a larger change, please open an issue first.

- **Agreement:** md-viewer is under the GPL, version 3 or later. A pull request can be merged once you have agreed to the [contributor agreement](CLA.md), by ticking the box in its description. You keep your copyright.
- **Code by others:** name its source and license in the pull request. It has to be compatible with the GPL, version 3.
- **Before you submit:** run `cargo fmt --check`, `cargo clippy` and `cargo test`. For the renderer, also run `cargo test --manifest-path crates/egui_commonmark/Cargo.toml`.
