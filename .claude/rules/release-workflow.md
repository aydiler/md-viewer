# Release Workflow

## The CHANGELOG is hand-written — never regenerate it

**Do not run `git-cliff -o CHANGELOG.md`.** It parses conventional commits, this
repository's history does not conform, and the generated file is sparse enough
that entire versions disappear (v0.1.4, v0.1.6 and v0.1.7 vanished on the
v0.1.8 attempt). Running it with `-o` overwrites the existing hand-written
prose with that degraded version.

If you want a starting point, `git-cliff --tag vX.Y.Z` prints to stdout and can
be read for inspiration. The entry itself is written by hand, in the style of
the existing ones: what changed, why, and the PR reference.

Recovery if it was run anyway: `git checkout CHANGELOG.md`.

See `docs/LESSONS.md`, "CHANGELOG.md is hand-curated".

## Before tagging

0. **Run the release dry run on `main` and wait for it to go green:**
   `gh workflow run release.yml --ref main`, then `gh run watch`. It builds
   Linux, macOS, Windows and the snap on the release's own runner images and
   publishes nothing (every publish job shows *skipped*). Its
   `crates-package-check` job also builds the package `cargo publish` would
   upload, against epaint from crates.io (devlog 077). Two releases were
   broken by things only the release workflow exercises: a retired runner image
   (`macos-14`, v0.3.1) and a crates.io-only build error (#215). Neither PR CI
   nor `cross-platform.yml` caught them before the tag.

1. **Everything intended for the release is merged to `main`,** and `main` is
   in sync with `origin/main`.

2. **Bump the version in `Cargo.toml` and `Cargo.lock`.**

   Edit the lockfile *surgically* — scope the change to the `md-viewer` block:

   ```
   name = "md-viewer"
   version = "0.1.7"      ->      version = "0.1.8"
   ```

   Never `sed` it. `sed -i 's/^version = "0.1.7"$/.../' Cargo.lock` rewrote five
   lines on the v0.1.8 attempt — four unrelated crates happened to sit at the
   same version and were silently given invalid ones. `cargo update -p md-viewer
   --precise X.Y.Z` from a clean tree is the unambiguous alternative.

   Always `git diff Cargo.lock` afterwards. Anything beyond the one line under
   `[[package]] name = "md-viewer"` is a mistake.

3. **If the vendored renderer changed, bump its workspace version too**
   (`crates/egui_commonmark/Cargo.toml`, `[workspace.package] version`). All
   three fork crates share it.

4. **Prepend a `## [X.Y.Z] - YYYY-MM-DD` section to `CHANGELOG.md`,** by hand.
   Add a matching `<release version="X.Y.Z" date="…">` at the top of
   `<releases>` in `data/io.github.aydiler.md-viewer.metainfo.xml` (a few
   user-facing bullets). CI's `version-sync` job fails if the newest metainfo
   release differs from `Cargo.toml`.

5. **Commit, then tag:** `git tag vX.Y.Z && git push origin vX.Y.Z`.

## What the tag sets off

Pushing the tag runs `.github/workflows/release.yml`, which publishes to
**four** places. It is not reversible by deleting the tag.

- **crates.io** — the `publish-crates` job runs `scripts/publish-crates.sh`,
  which publishes in dependency order with a 45 s sparse-index pause between
  steps: `egui_commonmark_backend_extended` → `..._macros_extended` →
  `..._extended` → `md-viewer`. Re-tagging is safe: "already uploaded" counts
  as success.

  The fork crates therefore do **not** need publishing by hand first. A local
  `cargo package -p md-viewer` *will* fail while the fork's new version is not
  yet on crates.io — that is expected and not a release blocker, because the
  pipeline publishes them earlier in the same run.

- **Snap Store** — built in CI with LXD. Never `snapcraft --destructive-mode`
  from this machine: its glibc is newer than the declared `base:`, and the
  resulting snap fails to start on the target distro (issue #3). If CI fails,
  fix CI.

- **AUR**, twice — `md-viewer` (source) and `md-viewer-bin`.

- **GitHub Release** with the platform tarballs.

## Verification worth doing before tagging

- `cargo test` at the root, and the renderer crates through their own manifest.
  **Two commands, because they are two workspaces** — the root command has no
  reason to descend into the renderer, so on its own it leaves the whole
  renderer untested and says nothing about it:

  ```bash
  cargo test --locked                                          # the app: 65
  cargo test --manifest-path crates/egui_commonmark/Cargo.toml  # the renderer: 148
  ```

  The second command needed a feature list until #185; it no longer does.
  `commonmark!` lives behind the `macros` feature and the examples that use it
  now declare `required-features`, so they are skipped instead of failing the
  build with `cannot find macro`. If you see that error, you are on a checkout
  from before #185 — it is not a broken tree.

  That plain form runs **default** features. CI additionally runs the renderer
  in the configuration the application actually uses, which is the one to
  repeat when touching feature-gated code:

  ```bash
  RENDERER_FEATURES=better_syntax_highlighting,svg,svg_text,load-images,fetch,mermaid,math,macros
  cargo test --manifest-path crates/egui_commonmark/Cargo.toml \
      -p egui_commonmark_extended --features "$RENDERER_FEATURES"   # 135, 1 ignored
  ```

  And once more on the vendored epaint, as CI's last `renderer` step does
  (devlog 173): the tests that need its bidi layout skip on crates.io epaint
  and run only here. The patch rewrites the renderer's lockfile, so restore it
  afterwards:

  ```bash
  MDV_BIDI_EPAINT=1 cargo test --manifest-path crates/egui_commonmark/Cargo.toml \
      -p egui_commonmark_extended --features "$RENDERER_FEATURES" \
      --config "patch.crates-io.epaint.path='$PWD/crates/epaint'"
  git checkout crates/egui_commonmark/Cargo.lock
  ```

  Compare test **inventories** rather than counts when checking that a branch
  lost nothing — `cargo test -- --list` piped through `comm`. The counts differ
  per configuration and per binary, so reading two totals invents regressions
  that are not there, and hides a test that silently stopped being one.
  (Measured and discussed in issue #122; the `required-features` cause is
  #185.)

- `scripts/scroll-regression.sh` and `scripts/visual-regression.sh`. Neither
  runs in CI — they need Xvfb, xdotool and ImageMagick — and between them they
  have caught several rendering defects that all three CI jobs passed.

- `scripts/typing-regression.sh target/release/md-viewer`: types into a 3 MB
  document in Edit and Split mode and fails when a save lands more than 0.8 s
  after the last key, or loses a key (devlog 223). It needs an optimised build,
  and a real window: the typing lag #414 fixed passed unit tests shaped like
  winit's events and showed only there. Run the guards one after another, never
  two at once.
