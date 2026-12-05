# nvopt AGENTS.md

GPU/game settings optimizer **TUI** for Windows. Sister project of [game-optimizer/](file:///D:/game-optimizer/AGENTS.md) (CLI flavor).

## Stack

Rust 2021. `ratatui` + `crossterm` for terminal UI. `tokio` + `reqwest` for async HTTP. `winreg` for Windows Registry reads. `quick-xml` for Lossless Scaling profile XML. `serde` + `toml` for config persistence.

## Commands

```powershell
cargo build --release
cargo run --release       # launches the TUI
cargo clippy
cargo fmt
```

No dedicated test suite. Run `cargo check` for fast type/syntax validation.

## Layout

`src/main.rs` is the entry point. Module structure mirrors [game-optimizer/](file:///D:/game-optimizer/AGENTS.md):

- `src/drivers/` — NVAPI / DRS calls
- `src/data/` — game discovery + external data sources
- `src/ai/` — model client + prompt templates
- `src/hardware/` — GPU/system info
- `src/tools/` — RTSS, Lossless Scaling
- `src/ui/` — ratatui widgets, layouts, event loop

## Conventions

- **Spaceduck-adjacent palette** — match existing color tokens, don't introduce raw hex inline.
- **No blocking I/O on the render thread** — long calls run on `tokio` and update via channels.
- **Read-only registry access by default** — DRS writes go through the same FFI guards as `game-optimizer` (when ported in).

## Notes

- Built for the same hardware target as `game-optimizer` (NVIDIA RTX, driver 595+). Most of the FFI knowledge transfers — consult the sibling project's `src/drivers/drs.rs` before writing new NVAPI bindings here.
- Workspace conventions: [D:\AGENTS.md](file:///D:/AGENTS.md).
