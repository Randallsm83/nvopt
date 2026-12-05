mod app;
mod config;
mod export;
mod hw;
mod library;
mod lossless;
mod models;
mod nvops;
mod pcgw;
mod recommend;
mod drs;
mod rtss;
mod search;
mod ui;

use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    ExecutableCommand,
};
use ratatui::prelude::*;
use std::io::stdout;

use app::{App, AppMode};
use models::OptimizationPreset;

#[tokio::main]
async fn main() -> Result<()> {
    // Load config
    let config = config::load_config()?;

    // Detect hardware
    eprintln!("Detecting hardware...");
    let hw = match hw::detect_hardware() {
        Ok(h) => {
            eprintln!("  GPU: {} ({}MB)", h.gpu_name, h.gpu_vram_mb);
            eprintln!("  CPU: {}", h.cpu_name);
            eprintln!("  Display: {}x{}@{}Hz", h.display_resolution.0, h.display_resolution.1, h.display_refresh_hz);
            eprintln!("  Tier: {}", h.gpu_tier.label());
            Some(h)
        }
        Err(e) => {
            eprintln!("Warning: Hardware detection failed: {e}");
            None
        }
    };

    // Detect games
    eprintln!("Scanning game libraries...");
    let games = library::detect_all_games(&config);
    let steam = games.iter().filter(|g| g.platform == models::GamePlatform::Steam).count();
    let epic  = games.iter().filter(|g| g.platform == models::GamePlatform::Epic).count();
    let gog   = games.iter().filter(|g| g.platform == models::GamePlatform::Gog).count();
    eprintln!("  Found {} games (Steam: {steam}, Epic: {epic}, GOG: {gog})", games.len());

    // Scan NVIDIA OPS data on disk
    eprintln!("Scanning NVIDIA OPS profiles...");
    let nvops_index = nvops::NvOpsIndex::scan();
    eprintln!("  Found {} game profiles", nvops_index.games.len());

    // Create app
    let mut app = App::new(config, hw, games, nvops_index);

    // Setup terminal
    enable_raw_mode()?;
    stdout().execute(EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout());
    let mut terminal = Terminal::new(backend)?;

    // Main loop
    let result = run_loop(&mut terminal, &mut app).await;

    // Cleanup
    disable_raw_mode()?;
    stdout().execute(LeaveAlternateScreen)?;

    result
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    loop {
        terminal.draw(|f| ui::draw(f, app))?;

        if event::poll(std::time::Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }

                match &app.mode {
                    AppMode::Search => match key.code {
                        KeyCode::Enter => {
                            app.status_message = format!("Searching for '{}'...", app.search_input);
                            terminal.draw(|f| ui::draw(f, app))?;
                            app.execute_search().await;
                        }
                        KeyCode::Esc => {
                            app.exit_search();
                        }
                        KeyCode::Backspace => {
                            app.search_input.pop();
                        }
                        KeyCode::Char(c) => {
                            app.search_input.push(c);
                        }
                        _ => {}
                    },
                    AppMode::Normal => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => {
                            app.should_quit = true;
                        }
                        KeyCode::Char('j') | KeyCode::Down => {
                            app.move_down();
                        }
                        KeyCode::Char('k') | KeyCode::Up => {
                            app.move_up();
                        }
                        KeyCode::Tab => {
                            app.next_section();
                        }
                        KeyCode::Char('/') => {
                            app.enter_search();
                        }
                        KeyCode::Enter => {
                            if let Some(g) = app.selected_game() {
                                app.status_message = format!("⟳ Fetching info for {}...", g.name);
                                terminal.draw(|f| ui::draw(f, app))?;
                            }
                            app.fetch_capabilities_for_selected().await;
                        }
                        KeyCode::Char('p') => {
                            app.pin_selected();
                        }
                        KeyCode::Char('e') => {
                            match app.export_selected() {
                                Ok(()) => {
                                    let name = app
                                        .selected_game()
                                        .map(|g| g.name.as_str())
                                        .unwrap_or("game");
                                    app.status_message =
                                        format!("Exported DRS (.nip) profile for {name}");
                                }
                                Err(e) => {
                                    app.status_message = format!("Export error: {e}");
                                }
                            }
                        }
                        KeyCode::Char('o') => {
                            app.open_pcgw();
                        }
                        KeyCode::Char('+') | KeyCode::Char('=') => {
                            app.adjust_ops_tier(1);
                        }
                        KeyCode::Char('-') => {
                            app.adjust_ops_tier(-1);
                        }
                        KeyCode::Char('1') => {
                            app.apply_preset_to_selected(OptimizationPreset::Competitive);
                        }
                        KeyCode::Char('2') => {
                            app.apply_preset_to_selected(OptimizationPreset::Performance);
                        }
                        KeyCode::Char('3') => {
                            app.apply_preset_to_selected(OptimizationPreset::Balanced);
                        }
                        KeyCode::Char('4') => {
                            app.apply_preset_to_selected(OptimizationPreset::Quality);
                        }
                        KeyCode::Char('r') => {
                            // Force re-fetch: bust PCGW cache and clear all data
                            if let Some(g) = app.selected_game() {
                                app.status_message = format!("⟳ Re-fetching info for {}...", g.name);
                                terminal.draw(|f| ui::draw(f, app))?;
                            }
                            app.force_refresh_selected().await;
                        }
                        KeyCode::Char('I') => {
                            // Inject display resolution into NVIDIA OPS metadata
                            app.inject_resolution_to_nvidia();
                        }
                        KeyCode::Char('t') => {
                            // Set RTSS FPS cap (refresh_hz - 3 for G-Sync)
                            app.apply_rtss_for_selected();
                        }
                        KeyCode::Char('T') => {
                            // Clear RTSS FPS cap
                            app.clear_rtss_for_selected();
                        }
                        _ => {}
                    },
                }

                if app.should_quit {
                    return Ok(());
                }
            }
        }
    }
}
