# Build Commands

```bash
cargo build              # Debug build
cargo build --profile quick        # Optimised, to try a change out or take screenshots: target/quick/md-viewer
cargo build --profile release-dev  # Only to measure speed: a rebuild takes over a minute
cargo build --release    # Release build (optimized for size)
cargo run                # Run debug build
cargo run -- file.md     # Open a specific file
cargo run -- file.md     # Live reload is enabled by default
cargo run -- file.md --no-watch  # Disable live reload
cargo clippy             # Lint check
scripts/ui-check.sh      # After any visible change: contrast, cut-off text, keyboard; look at the pictures it saves
make install             # Build release and install to ~/.local/bin
```

The release profile is configured for minimal binary size (`opt-level = "z"`, LTO, strip symbols).

**Which optimised build:** `quick` by default. A rebuild after an edit takes about 11 s, with `release-dev` 93 s. Use `release-dev` only for speed measurements: scrolling costs 1.3 to 1.5 times as much per frame in a `quick` build, so its numbers cannot be compared with those in the devlogs. The same goes for `cargo test`.
