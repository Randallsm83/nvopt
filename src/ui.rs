use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
    Frame,
};

use crate::app::{App, AppMode, ListSection};
use crate::models::{Game, OptimizationPreset};

const ACCENT: Color = Color::Rgb(0xB3, 0xA1, 0xE6); // spaceduck purple
const HIGHLIGHT: Color = Color::Rgb(0x5C, 0xCC, 0x96); // spaceduck green
const NVGREEN: Color = Color::Rgb(0x76, 0xB9, 0x00); // nvidia green
const DIM: Color = Color::Rgb(0x68, 0x68, 0x80);
const WARN: Color = Color::Rgb(0xE3, 0x94, 0x00); // spaceduck orange

pub fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Title
            Constraint::Min(10),   // Main content
            Constraint::Length(3), // Status/search bar
        ])
        .split(f.area());

    draw_title(f, chunks[0]);
    draw_main(f, app, chunks[1]);
    draw_status(f, app, chunks[2]);
}

fn draw_title(f: &mut Frame, area: Rect) {
    let title = Paragraph::new(Line::from(vec![
        Span::styled(" nvopt ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
        Span::styled("│ GPU Game Settings Optimizer", Style::default().fg(DIM)),
    ]));
    f.render_widget(title, area);
}

fn draw_main(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(35), Constraint::Percentage(65)])
        .split(area);

    draw_game_list(f, app, chunks[0]);
    draw_detail_panel(f, app, chunks[1]);
}

fn draw_game_list(f: &mut Frame, app: &App, area: Rect) {
    let mut items: Vec<ListItem> = Vec::new();

    // Section: Installed
    let installed_active = matches!(app.active_section, ListSection::Installed);
    let header_style = if installed_active {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(DIM)
    };
    items.push(ListItem::new(Line::from(Span::styled(
        format!("─ Installed ({}) ─", app.installed_games.len()),
        header_style,
    ))));
    for (i, game) in app.installed_games.iter().enumerate() {
        let selected = installed_active && i == app.selected_index;
        items.push(make_game_item(game, selected, true));
    }

    // Section: Watchlist
    if !app.watchlist_games.is_empty() {
        let wl_active = matches!(app.active_section, ListSection::Watchlist);
        let header_style = if wl_active {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(DIM)
        };
        items.push(ListItem::new(Line::from(Span::styled(
            format!("─ Watchlist ({}) ─", app.watchlist_games.len()),
            header_style,
        ))));
        for (i, game) in app.watchlist_games.iter().enumerate() {
            let selected = wl_active && i == app.selected_index;
            items.push(make_game_item(game, selected, false));
        }
    }

    // Section: Search Results
    if !app.search_results.is_empty() {
        let sr_active = matches!(app.active_section, ListSection::SearchResults);
        let header_style = if sr_active {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(DIM)
        };
        items.push(ListItem::new(Line::from(Span::styled(
            format!("─ Search ({}) ─", app.search_results.len()),
            header_style,
        ))));
        for (i, game) in app.search_results.iter().enumerate() {
            let selected = sr_active && i == app.selected_index;
            items.push(make_game_item(game, selected, false));
        }
    }

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::RIGHT)
            .border_style(Style::default().fg(DIM)),
    );
    f.render_widget(list, area);
}

fn make_game_item(game: &Game, selected: bool, show_icon: bool) -> ListItem<'static> {
    let prefix = if selected { "▸ " } else { "  " };
    let icon = if show_icon {
        format!("{} ", game.platform.icon())
    } else {
        String::new()
    };
    let has_data = if game.nvops_profile.is_some() {
        "◆" // NVIDIA OPS available
    } else if game.capabilities.is_some() {
        "●"
    } else {
        "○"
    };

    let style = if selected {
        Style::default().fg(HIGHLIGHT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };

    let data_style = if game.nvops_profile.is_some() {
        Style::default().fg(NVGREEN)
    } else if game.capabilities.is_some() {
        Style::default().fg(HIGHLIGHT)
    } else {
        Style::default().fg(DIM)
    };

    ListItem::new(Line::from(vec![
        Span::styled(prefix.to_string(), style),
        Span::styled(icon, style),
        Span::styled(game.name.clone(), style),
        Span::raw(" "),
        Span::styled(has_data.to_string(), data_style),
    ]))
}

fn draw_detail_panel(f: &mut Frame, app: &App, area: Rect) {
    let game = match app.selected_game() {
        Some(g) => g,
        None => {
            let empty = Paragraph::new("Select a game and press Enter to fetch recommendations")
                .style(Style::default().fg(DIM))
                .block(Block::default().borders(Borders::NONE));
            f.render_widget(empty, area);
            return;
        }
    };

    let mut lines: Vec<Line<'static>> = Vec::new();

    // Game header
    lines.push(Line::from(Span::styled(
        game.name.clone(),
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    )));

    // Developer info (from PCGW)
    if let Some(ref caps) = game.capabilities {
        if let Some(ref dev) = caps.developers {
            lines.push(Line::from(vec![
                Span::styled("Developer: ", Style::default().fg(DIM)),
                Span::raw(dev.clone()),
            ]));
        }
    }

    // Capabilities (from PCGW)
    if let Some(ref caps) = game.capabilities {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─ Capabilities ─",
            Style::default().fg(ACCENT),
        )));
        add_cap_line(&mut lines, "4K", caps.supports_4k);
        add_cap_line(&mut lines, "HDR", caps.supports_hdr);
        add_cap_line(&mut lines, "Ultrawide", caps.supports_ultrawide);
        add_cap_line(&mut lines, "DLSS", caps.supports_dlss);
        add_cap_line(&mut lines, "FSR", caps.supports_fsr);
        add_cap_line(&mut lines, "Ray Tracing", caps.supports_ray_tracing);
        add_cap_line(&mut lines, "Frame Gen", caps.supports_frame_gen);
        if let Some(ref api) = caps.graphics_api {
            lines.push(Line::from(vec![
                Span::styled("  API: ", Style::default().fg(DIM)),
                Span::raw(api.clone()),
            ]));
        }
    }

    // NVIDIA OPS — shown independently of PCGW
    if let Some(ref nvops) = game.nvops_profile {
        let current_preset = nvops.current_preset();
        let base_fps = app.hw.as_ref().map(|hw| {
            let target = nvops.target_fps.unwrap_or(60);
            (hw.gpu_tier.fps_multiplier() * target as f64).round() as u32
        });

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─  NVIDIA Optimal Settings ─",
            Style::default().fg(NVGREEN).add_modifier(Modifier::BOLD),
        )));

        // ── Preset selector row ──
        // Four 15-char columns: Competitive / Performance / Balanced / Quality
        const COL: usize = 15;
        let mut preset_spans: Vec<Span<'static>> = vec![Span::raw("  ")];
        for preset in OptimizationPreset::all() {
            let selected = preset == current_preset;
            let label = if selected {
                format!("[{}]", preset.label())
            } else {
                format!(" {} ", preset.label())
            };
            let padded = format!("{label:<COL$}");
            let style = if selected {
                Style::default().fg(NVGREEN).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(DIM)
            };
            preset_spans.push(Span::styled(padded, style));
        }
        lines.push(Line::from(preset_spans));

        // ── FPS estimates row (only when hw is known) ──
        if let Some(base) = base_fps {
            let mut fps_spans: Vec<Span<'static>> = vec![Span::raw("  ")];
            for preset in OptimizationPreset::all() {
                let pops = nvops.pops_for_preset(preset);
                let (fps, unc) = nvops.estimate_fps(pops, base);
                let selected = preset == current_preset;
                let text = format!("{fps}±{unc}fps");
                let padded = format!("{text:<COL$}");
                let style = if selected {
                    Style::default().fg(NVGREEN).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(DIM)
                };
                fps_spans.push(Span::styled(padded, style));
            }
            lines.push(Line::from(fps_spans));

            // ── Before / after comparison (when not at Balanced) ──
            if current_preset != OptimizationPreset::Balanced {
                let bal_pops = nvops.pops_for_preset(OptimizationPreset::Balanced);
                let (bal_fps, bal_unc) = nvops.estimate_fps(bal_pops, base);
                let (cur_fps, cur_unc) = nvops.estimate_fps(nvops.selected_pops, base);
                let delta = cur_fps as i32 - bal_fps as i32;
                let delta_str = if delta >= 0 {
                    format!("+{delta}fps")
                } else {
                    format!("{delta}fps")
                };
                let delta_color = if delta > 0 { NVGREEN } else { WARN };
                lines.push(Line::from(vec![
                    Span::styled("  Balanced: ", Style::default().fg(DIM)),
                    Span::styled(
                        format!("{bal_fps}±{bal_unc}fps"),
                        Style::default().fg(DIM),
                    ),
                    Span::styled("  →  ", Style::default().fg(DIM)),
                    Span::styled(
                        format!("{}: ", current_preset.label()),
                        Style::default().fg(NVGREEN),
                    ),
                    Span::styled(
                        format!("{cur_fps}±{cur_unc}fps"),
                        Style::default().fg(NVGREEN).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled("  (", Style::default().fg(DIM)),
                    Span::styled(delta_str, Style::default().fg(delta_color).add_modifier(Modifier::BOLD)),
                    Span::styled(")", Style::default().fg(DIM)),
                ]));
            }
        }

        // ── Quality bracket + resolution source ──
        let bracket = nvops.bracket_label();
        if !bracket.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("  Quality: ", Style::default().fg(DIM)),
                Span::styled(bracket, Style::default().fg(NVGREEN)),
                Span::styled("  (+/- to fine-tune)", Style::default().fg(DIM)),
            ]));
        }
        lines.push(Line::from(vec![
            Span::styled("  Based on: ", Style::default().fg(DIM)),
            Span::styled(
                nvops.resolution_source.clone(),
                Style::default().fg(Color::White),
            ),
        ]));
        if let Some(fps) = nvops.target_fps {
            lines.push(Line::from(vec![
                Span::styled("  NVIDIA target: ", Style::default().fg(DIM)),
                Span::styled(
                    format!("{fps}fps"),
                    Style::default().fg(WARN).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" (playability baseline)", Style::default().fg(DIM)),
            ]));
        }
        lines.push(Line::from(""));

        let has_vsync_setting = nvops.setting_names.iter().any(|n| {
            let lower = n.to_lowercase();
            lower.contains("vsync") || lower.contains("v-sync") || lower.contains("vertical sync")
        });

        for setting in nvops.recommended_settings() {
            add_setting_line(&mut lines, &setting.name, &setting.value);
        }

        // VSync note: DRS defers to in-game but OPS may not include it
        if !has_vsync_setting {
            let has_vrr = game
                .drs_profile
                .as_ref()
                .map(|d| {
                    d.settings.iter().any(|s| {
                        s.name.contains("Variable Refresh Rate")
                            || s.name.contains("VRR")
                            || s.name.contains("G-SYNC")
                    })
                })
                .unwrap_or(false);
            if has_vrr {
                lines.push(Line::from(vec![
                    Span::styled("  VSync: ", Style::default().fg(DIM)),
                    Span::styled(
                        "Off recommended",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" (VRR/G-SYNC active in driver)", Style::default().fg(DIM)),
                ]));
            }
        }
    }

    // Driver settings (game-aware recommendations)
    if let Some(ref drs) = game.drs_profile {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─ Driver Settings (recommended) ─",
            Style::default().fg(HIGHLIGHT),
        )));
        for s in drs.settings.iter() {
            let v = s
                .value_name
                .as_ref()
                .map(|x| x.as_str())
                .unwrap_or("");
            let shown = if v.is_empty() {
                format!("0x{:08X}", s.value)
            } else {
                format!("{} (0x{:08X})", v, s.value)
            };
            add_setting_line(&mut lines, &s.name, &shown);
        }
        if !drs.notes.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "─ Notes ─",
                Style::default().fg(WARN),
            )));
            for note in &drs.notes {
                lines.push(Line::from(Span::styled(
                    format!("  {note}"),
                    Style::default().fg(WARN),
                )));
            }
        }
    }

    // Legacy fallback (only if no NVIDIA OPS)
    if game.nvops_profile.is_none() {
        if let Some(ref rec) = game.recommendations {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "─ Estimated Settings (no NVIDIA OPS) ─",
                Style::default().fg(DIM),
            )));

            add_setting_line(&mut lines, "Preset", &rec.overall_preset.to_string());
            add_setting_line(&mut lines, "Resolution", &rec.resolution_scale.to_string());
            add_setting_line(&mut lines, "Upscaling", &rec.upscaling.to_string());
            add_setting_line(&mut lines, "Textures", &rec.texture_quality.to_string());
            add_setting_line(&mut lines, "Shadows", &rec.shadow_quality.to_string());
            add_setting_line(&mut lines, "Ray Tracing", &rec.ray_tracing.to_string());
            add_setting_line(&mut lines, "Anti-Aliasing", &rec.anti_aliasing.to_string());
            add_setting_line(
                &mut lines,
                "Frame Gen",
                if rec.frame_gen { "On" } else { "Off" },
            );
            add_setting_line(
                &mut lines,
                "V-Sync",
                if rec.vsync { "On" } else { "Off (G-SYNC)" },
            );
            if let Some(fps) = rec.max_fps {
                add_setting_line(&mut lines, "Max FPS", &format!("{fps} Hz"));
            }

            if !rec.notes.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "─ Notes ─",
                    Style::default().fg(WARN),
                )));
                for note in &rec.notes {
                    lines.push(Line::from(Span::styled(
                        format!("  {note}"),
                        Style::default().fg(WARN),
                    )));
                }
            }
        }
    }

    // ── Tools: RTSS and Lossless Scaling ──
    {
        let rtss_installed = app.rtss.is_installed();
        let ls_configured  = app.lossless.as_ref().map(|ls| ls.has_settings()).unwrap_or(false);

        if rtss_installed || ls_configured {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "─ Tools ─",
                Style::default().fg(ACCENT),
            )));

            // RTSS row
            let (rtss_icon, rtss_color, rtss_text) = if !rtss_installed {
                ("○", DIM, "RTSS not installed".to_string())
            } else {
                match game.rtss_fps_limit {
                    Some(0) | None => ("●", DIM, "no cap set  [t = set refresh-3 | T = clear]".to_string()),
                    Some(fps) => ("◆", HIGHLIGHT, format!("{fps} FPS cap  [T = clear]"))
                }
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  {rtss_icon} RTSS  "), Style::default().fg(rtss_color)),
                Span::styled(rtss_text, Style::default().fg(rtss_color)),
            ]));

            // Lossless Scaling row
            let (ls_icon, ls_color, ls_text) = if !ls_configured {
                ("○", DIM, "LS not configured".to_string())
            } else {
                match &game.ls_profile_title {
                    None => ("●", DIM, "no profile for this game".to_string()),
                    Some(title) => ("◆", HIGHLIGHT, title.clone()),
                }
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  {ls_icon} LS    "), Style::default().fg(ls_color)),
                Span::styled(ls_text, Style::default().fg(ls_color)),
            ]));
        }
    }

    // Prompt only when nothing is loaded yet
    if game.capabilities.is_none() && game.nvops_profile.is_none() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Press Enter to fetch game info & recommendations",
            Style::default().fg(DIM),
        )));
    }

    // Keybinds help
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "─ Keys ─",
        Style::default().fg(DIM),
    )));
    lines.push(Line::from(Span::styled(
        "  Enter: fetch │ /: search │ Tab: section │ 1-4: preset │ +/-: fine-tune │ p: pin │ e: export │ o: PCGW │ q: quit",
        Style::default().fg(DIM),
    )));
    lines.push(Line::from(Span::styled(
        "  t: RTSS cap │ T: clear RTSS │ I: inject resolution │ r: re-fetch",
        Style::default().fg(DIM),
    )));

    let paragraph = Paragraph::new(lines)
        .block(Block::default().borders(Borders::NONE))
        .wrap(Wrap { trim: true });
    f.render_widget(paragraph, area);
}

fn add_cap_line(lines: &mut Vec<Line<'static>>, label: &str, value: Option<bool>) {
    let (icon, color) = match value {
        Some(true) => ("✓", HIGHLIGHT),
        Some(false) => ("✗", Color::Red),
        None => ("?", DIM),
    };
    lines.push(Line::from(vec![
        Span::styled(format!("  {icon} "), Style::default().fg(color)),
        Span::raw(label.to_string()),
    ]));
}

fn add_setting_line(lines: &mut Vec<Line<'static>>, label: &str, value: &str) {
    lines.push(Line::from(vec![
        Span::styled(
            format!("  {label}: "),
            Style::default().fg(DIM),
        ),
        Span::styled(
            value.to_string(),
            Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
        ),
    ]));
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    match app.mode {
        AppMode::Search => {
            let input = Paragraph::new(Line::from(vec![
                Span::styled(" Search: ", Style::default().fg(ACCENT)),
                Span::raw(&app.search_input),
                Span::styled("█", Style::default().fg(HIGHLIGHT)),
            ]))
            .block(
                Block::default()
                    .borders(Borders::TOP)
                    .border_style(Style::default().fg(ACCENT)),
            );
            f.render_widget(input, area);
        }
        AppMode::Normal => {
            let status = Paragraph::new(Line::from(Span::styled(
                format!(" {}", &app.status_message),
                Style::default().fg(DIM),
            )))
            .block(
                Block::default()
                    .borders(Borders::TOP)
                    .border_style(Style::default().fg(DIM)),
            );
            f.render_widget(status, area);
        }
    }
}
