# AGENTS.md

Guidance for AI coding agents working in this repository.

## Project purpose

A Rust terminal UI for picking optimal NVIDIA GPU settings per game. Detects local hardware (GPU, CPU, display), scans the Steam library, queries [PCGamingWiki](https://www.pcgamingwiki.com) for per-game capabilities, and emits NVIDIA Driver Settings (DRS) profiles tuned to the host's GPU tier.

There is no README. This file is the project's primary documentation.

## Key technologies

- **Rust 2021**, single binary
- **ratatui 0.29** + **crossterm 0.28** — terminal UI
- **tokio 1** + **reqwest 0.12** — async runtime and HTTP client (used for PCGW API calls)
- **serde / serde_json / toml** — config and cache serialization
- **winreg 0.55** — Windows registry access (hardware detection, DRS export)
- **anyhow + thiserror** — error handling (anyhow for application errors, thiserror reserved for library-style domain errors)
- **dirs 6** — XDG / platform-aware config paths
- **quick-xml 0.37** — Lossless Scaling `Settings.xml` profiles

## Platform constraint

**This is a Windows-only binary.** The `winreg` dependency makes the crate refuse to compile on macOS or Linux. Don't attempt `cargo build` on a non-Windows machine — that's expected to fail at link time, not a bug.

If you're an agent on macOS or Linux: you can read, edit, and reason about the code, but you cannot run it locally. `cargo check --target x86_64-pc-windows-gnu` *might* work with a cross toolchain installed, but the maintainer's normal workflow is to build on the Windows host.

## Commands

```bash
cargo build --release   # primary build (Windows only)
cargo check             # syntax/type check (Windows only)
cargo clippy
cargo run               # launches the TUI; prints hardware + Steam scan to stderr first
```

There are no tests.

## Code structure

```
src/
├── main.rs        # entry: hardware detection → Steam scan → TUI launch
├── app.rs         # App state machine (AppMode), input handling
├── ui.rs          # ratatui rendering (tabs, lists, status)
├── models.rs      # core types: HardwareProfile, GpuTier, Game, GameCapabilities, DrsProfile, DrsSetting, etc.
├── config.rs      # AppConfig, load/save under platform config dir; cache_dir() helper
├── hw.rs          # hardware detection (GPU, CPU, display) — shells out to system tools
├── library.rs     # game library scans: Steam (multiple library paths), Epic manifests, GOG goggame-*.info
├── search.rs      # game search across detected library
├── pcgw.rs        # PCGamingWiki API client; cached responses under cache_dir()
├── recommend.rs   # pure function: (HardwareProfile, GameCapabilities) → RecommendedSettings
├── drs.rs         # NVAPI Setting IDs (from NvApiDriverSettings.h) → DrsProfile/DrsSetting
├── nvops.rs       # NVIDIA App optimal-settings (OPS) index: quality tiers per game, picked by display resolution
├── rtss.rs        # RTSS per-exe profiles: read, write, set or clear an FPS limit
├── lossless.rs    # Lossless Scaling profiles in Settings.xml; frame generation recommendation
└── export.rs      # write DRS profile to disk (used by the user to apply via NVIDIA Profile Inspector)
```

The dataflow in `main.rs` is: **detect → scan → recommend → render**. Hardware detection failures are non-fatal (TUI still launches with `hw = None`), Steam scan failures are non-fatal too.

## Conventions

- **`anyhow::Result<T>` at API boundaries**, `?` to propagate, `anyhow::Context` to annotate.
- **`thiserror`** is currently a dependency but unused in non-trivial ways — reserve for genuine domain errors that callers need to match on.
- **Models live in `models.rs`**, not next to the code that uses them — touching a model means scanning multiple modules for downstream impact.
- **Config and cache dirs come from `dirs`**, never hardcode `~/.config/nvopt`.
- **No `unsafe`** in this codebase. Any new `unsafe` block needs a comment explaining the invariant.

## Gotchas

- `drs.rs` hardcodes NVAPI setting IDs from the NVIDIA SDK header `NvApiDriverSettings.h`. If you're adding a new DRS setting, look up the canonical ID in that header — do not invent values.
- `pcgw.rs` caches responses to disk via `cache_dir()`. If a test or change seems to be ignoring API updates, clear the cache directory or version the cache filenames.
- The `app::AppMode` enum drives screen routing; adding a screen means a variant *and* a render arm in `ui.rs` *and* an input arm in `app.rs`. Forgetting any one of those produces a "dead" mode.
- `library::detect_steam_games` returns `Vec<Game>` (not `Result`) when callers want graceful degradation — the function internally swallows per-library-path errors. Don't change its signature without updating `main.rs`'s `unwrap_or_else`.

## What's missing

- **No README.** A short README aimed at end users (install, use, generate a profile) would be helpful but doesn't yet exist.
- **No tests.** `recommend.rs` is a pure function and is the obvious first candidate for unit tests.
- **No CI.** No GitHub Actions / GitLab CI configured.
