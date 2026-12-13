# Release CI and README

Status: ready-for-agent
Blocked by: 03, 04, 05, 06, 07
Needs: push to GitHub and run a tag build

## What

- GitHub Actions release workflow on version tags: build unsigned Tauri bundles for macOS (universal or arm64 + x86_64), Windows (`.msi` or `.exe`), and Linux (`.AppImage` and `.deb`), and attach them to a GitHub Release.
- README:
  - what Auto Click does, with the glossary terms
  - macOS: opening an unsigned app past Gatekeeper; granting Accessibility and Input Monitoring
  - Windows: SmartScreen warning; clicks do not reach administrator windows unless Auto Click runs as administrator
  - Linux: adding the user to the `input` group and logging back in; a plain statement that on Wayland this lets Auto Click read every key pressed on the machine; which features are unavailable on Wayland and why
  - out of scope: anti-cheat, auto-update
- No auto-update, no code signing.

## Done when

Pushing a tag produces a Release with installable artifacts for all three OSes, and a fresh install on each follows the README without extra steps.

## Comments

### 2026-12-13

Wrote `.github/workflows/release.yml` and `README.md`. `app/tauri.conf.json` unchanged. The workflow has NOT been run: the repo is not on GitHub yet. YAML parses (checked with Ruby); no actionlint.

Workflow choices:
- Triggers: tags `v*` and `workflow_dispatch` (a manual run uses the branch name as the tag, so it is only for experiments). `permissions: contents: write`, draft release, not prerelease.
- macOS: one `universal-apple-darwin` build (`--bundles app,dmg`, both Rust targets installed) so there is a single download for Apple Silicon and Intel, instead of two jobs.
- Windows: `--bundles msi,nsis`. Linux (ubuntu-22.04): `--bundles deb,appimage`, with libwebkit2gtk-4.1-dev, libayatana-appindicator3-dev, librsvg2-dev, libssl-dev, patchelf. libxdo-dev from ci.yml is omitted (not needed; X11 backend is pure Rust).
- There is no package.json, so `tauri-action` is given `tauriScript: cargo tauri` and `projectPath: app`, and the CLI is installed with `cargo install tauri-cli --version '^2' --locked` (slow without a cache; rust-cache helps).
- Actions pinned to majors: checkout@v4, rust-toolchain@stable, rust-cache@v2, tauri-action@v0.

README claims worth checking on real hardware: the macOS relaunch-after-Input-Monitoring note (from issue 03 caveat), F6 still reaching the focused app, AppImage executable bit, udev reload command, and that `--bundles` filters and the universal macOS build work in CI.
