use anyhow::Result;

use crate::config::{self, AppConfig, parse_resolution_override};
use crate::models::{self, *};
use crate::nvops::NvOpsIndex;
use crate::pcgw::PcgwClient;
use crate::search::GameSearch;

pub enum AppMode {
    Normal,
    Search,
}

pub enum ListSection {
    Installed,
    Watchlist,
    SearchResults,
}

pub struct App {
    pub _config: AppConfig,
    pub hw: Option<HardwareProfile>,
    pub nvops_index: NvOpsIndex,
    pub installed_games: Vec<Game>,
    pub watchlist_games: Vec<Game>,
    pub search_results: Vec<Game>,
    pub selected_index: usize,
    pub active_section: ListSection,
    pub mode: AppMode,
    pub search_input: String,
    pub status_message: String,
    pub pcgw: PcgwClient,
    pub searcher: GameSearch,
    pub should_quit: bool,
    pub rtss: crate::rtss::RtssManager,
    pub lossless: Option<crate::lossless::LosslessScaling>,
}

impl App {
    pub fn new(config: AppConfig, hw: Option<HardwareProfile>, games: Vec<Game>, nvops_index: NvOpsIndex) -> Self {
        let pcgw = PcgwClient::new(config.cache_ttl_hours);
        let searcher = GameSearch::new();

        // Load watchlist
        let watchlist_entries = config::load_watchlist().unwrap_or_default();
        let watchlist_games: Vec<Game> = watchlist_entries
            .into_iter()
            .map(|e| Game {
                    name: e.name,
                    steam_app_id: e.steam_app_id,
                    platform: GamePlatform::Steam,
                    install_path: None,
                    installed: false,
                    pinned: true,
                    capabilities: None,
                    recommendations: None,
                    drs_profile: None,
                    nvops_profile: None,
                    rtss_fps_limit: None,
                    ls_profile_title: None,
                })
            .collect();

        let status_message = if let Some(ref hw) = hw {
            hw.to_string()
        } else {
            "Hardware detection failed".to_string()
        };

        let rtss = crate::rtss::RtssManager::new();
        let lossless = crate::lossless::LosslessScaling::new().ok();

        Self {
            _config: config,
            hw,
            nvops_index,
            installed_games: games,
            watchlist_games,
            search_results: Vec::new(),
            selected_index: 0,
            active_section: ListSection::Installed,
            mode: AppMode::Normal,
            search_input: String::new(),
            status_message,
            pcgw,
            searcher,
            should_quit: false,
            rtss,
            lossless,
        }
    }

    pub fn active_list(&self) -> &[Game] {
        match self.active_section {
            ListSection::Installed => &self.installed_games,
            ListSection::Watchlist => &self.watchlist_games,
            ListSection::SearchResults => &self.search_results,
        }
    }

    pub fn active_list_mut(&mut self) -> &mut Vec<Game> {
        match self.active_section {
            ListSection::Installed => &mut self.installed_games,
            ListSection::Watchlist => &mut self.watchlist_games,
            ListSection::SearchResults => &mut self.search_results,
        }
    }

    pub fn selected_game(&self) -> Option<&Game> {
        self.active_list().get(self.selected_index)
    }

    pub fn move_up(&mut self) {
        if self.selected_index > 0 {
            self.selected_index -= 1;
        }
    }

    pub fn move_down(&mut self) {
        let len = self.active_list().len();
        if len > 0 && self.selected_index < len - 1 {
            self.selected_index += 1;
        }
    }

    pub fn next_section(&mut self) {
        self.active_section = match self.active_section {
            ListSection::Installed => ListSection::Watchlist,
            ListSection::Watchlist => ListSection::SearchResults,
            ListSection::SearchResults => ListSection::Installed,
        };
        self.selected_index = 0;
    }

    pub fn enter_search(&mut self) {
        self.mode = AppMode::Search;
        self.search_input.clear();
    }

    pub fn exit_search(&mut self) {
        self.mode = AppMode::Normal;
    }

    pub async fn execute_search(&mut self) {
        let query = self.search_input.clone();
        self.status_message = format!("Searching for '{query}'...");

        match self.searcher.search(&query).await {
            Ok(results) => {
                let count = results.len();
                self.search_results = results;
                self.active_section = ListSection::SearchResults;
                self.selected_index = 0;
                self.status_message = format!("Found {count} results for '{query}'");
            }
            Err(e) => {
                self.status_message = format!("Search error: {e}");
            }
        }

        self.mode = AppMode::Normal;
    }

    pub async fn fetch_capabilities_for_selected(&mut self) {
        self.fetch_capabilities_impl(false).await;
    }

    pub async fn force_refresh_selected(&mut self) {
        // Clear all cached data for a true refresh
        let idx = self.selected_index;
        let steam_id = self.active_list().get(idx).and_then(|g| g.steam_app_id);
        if let Some(app_id) = steam_id {
            self.pcgw.bust_cache(app_id);
        }
        {
            let list = self.active_list_mut();
            if let Some(g) = list.get_mut(idx) {
                g.capabilities = None;
                g.recommendations = None;
                g.drs_profile = None;
                g.nvops_profile = None;
            }
        }
        self.fetch_capabilities_impl(false).await;
    }

    async fn fetch_capabilities_impl(&mut self, _force: bool) {
        let game = match self.active_list().get(self.selected_index) {
            Some(g) => g.clone(),
            None => return,
        };

        // Skip if we already have both PCGW + OPS data
        if game.capabilities.is_some() && game.nvops_profile.is_some() {
            return;
        }

        // Always try to load NVIDIA OPS from disk (instant, no network)
        let nvops_profile = if game.nvops_profile.is_none() {
            self.load_nvops_for_game(&game.name)
        } else {
            None
        };

        // Apply OPS immediately so it shows even if PCGW is slow/down
        if let Some(ref profile) = nvops_profile {
            let idx = self.selected_index;
            let list = self.active_list_mut();
            if let Some(g) = list.get_mut(idx) {
                g.nvops_profile = Some(profile.clone());
            }
        }

        // Load RTSS profile for this game (fast, synchronous)
        {
            let exe = Self::game_exe(&game.name);
            let rtss_fps = self.rtss.get_profile(&exe).and_then(|p| p.framerate_limit);
            let idx = self.selected_index;
            if let Some(g) = self.active_list_mut().get_mut(idx) {
                g.rtss_fps_limit = rtss_fps;
            }
        }

        // Load Lossless Scaling profile for this game (fast, synchronous)
        {
            let ls_title = if let Some(ref ls) = self.lossless {
                ls.get_profile(&game.name).ok().flatten().map(|p| p.title)
            } else {
                None
            };
            let idx = self.selected_index;
            if let Some(g) = self.active_list_mut().get_mut(idx) {
                g.ls_profile_title = ls_title;
            }
        }

        // Now try PCGW (network call)
        let app_id = match game.steam_app_id {
            Some(id) => id,
            None => {
                // No Steam ID — just show whatever OPS we got
                if nvops_profile.is_some() {
                    self.status_message = format!("Loaded NVIDIA OPS for {}", game.name);
                }
                return;
            }
        };

        if game.capabilities.is_some() {
            // Already have PCGW, just needed OPS (loaded above)
            if nvops_profile.is_some() {
                self.status_message = format!("Loaded NVIDIA OPS for {}", game.name);
            }
            return;
        }

        self.status_message = format!("Fetching PCGW info for {}...", game.name);

        match self.pcgw.get_capabilities(app_id).await {
            Ok(Some(caps)) => {
                let (drs_profile, legacy_rec) = if let Some(ref hw) = self.hw {
                    let nvops_ref = self.active_list().get(self.selected_index).and_then(|g| g.nvops_profile.as_ref());
                    let drs = crate::drs::build_default_profile(hw, &caps, nvops_ref);
                    let legacy = Some(crate::recommend::recommend(hw, &caps));
                    (Some(drs), legacy)
                } else {
                    (None, None)
                };

                let idx = self.selected_index;
                let list = self.active_list_mut();
                if let Some(g) = list.get_mut(idx) {
                    g.capabilities = Some(caps);
                    g.drs_profile = drs_profile;
                    g.recommendations = legacy_rec;
                }
                self.status_message = format!("Loaded info for {}", game.name);
            }
            Ok(None) => {
                self.status_message = if nvops_profile.is_some() {
                    format!("No PCGW data for {} (showing NVIDIA OPS)", game.name)
                } else {
                    format!("No PCGW data found for {}", game.name)
                };
            }
            Err(e) => {
                self.status_message = if nvops_profile.is_some() {
                    format!("PCGW unavailable for {} (showing NVIDIA OPS)", game.name)
                } else {
                    format!("Error fetching {}: {e}", game.name)
                };
            }
        }
    }

    /// Resolve the effective display resolution: config override > hw detection > default.
    fn resolved_display_res(&self) -> (u32, u32) {
        if let Some(ref ov) = self._config.resolution_override {
            if let Some(res) = parse_resolution_override(ov) {
                return res;
            }
        }
        self.hw
            .as_ref()
            .map(|h| h.display_resolution)
            .unwrap_or((2560, 1440))
    }

    /// Try to load NVIDIA OPS profile for a game from the on-disk NvBackend data.
    fn load_nvops_for_game(&self, game_name: &str) -> Option<NvOpsProfile> {
        let game_id = self.nvops_index.find_game_id(game_name)?;
        let display_res = self.resolved_display_res();
        match self.nvops_index.load_profile(&game_id, display_res) {
            Ok(profile) => Some(profile),
            Err(_) => None,
        }
    }

    pub fn pin_selected(&mut self) {
        if !matches!(self.active_section, ListSection::SearchResults) {
            return;
        }
        if let Some(game) = self.search_results.get(self.selected_index) {
            let entry = WatchlistEntry {
                name: game.name.clone(),
                steam_app_id: game.steam_app_id,
            };

            // Check not already in watchlist
            let already = self
                .watchlist_games
                .iter()
                .any(|g| g.steam_app_id == game.steam_app_id);

            if !already {
                self.watchlist_games.push(Game {
                    name: entry.name.clone(),
                    steam_app_id: entry.steam_app_id,
                    platform: GamePlatform::Steam,
                    install_path: None,
                    installed: false,
                    pinned: true,
                    capabilities: game.capabilities.clone(),
                    recommendations: game.recommendations.clone(),
                    drs_profile: game.drs_profile.clone(),
                    nvops_profile: game.nvops_profile.clone(),
                    rtss_fps_limit: game.rtss_fps_limit,
                    ls_profile_title: game.ls_profile_title.clone(),
                });

                // Save watchlist
                let entries: Vec<WatchlistEntry> = self
                    .watchlist_games
                    .iter()
                    .map(|g| WatchlistEntry {
                        name: g.name.clone(),
                        steam_app_id: g.steam_app_id,
                    })
                    .collect();
                let _ = config::save_watchlist(&entries);

                self.status_message = format!("Pinned '{}' to watchlist", entry.name);
            } else {
                self.status_message = format!("'{}' already in watchlist", game.name);
            }
        }
    }

    pub fn export_selected(&self) -> Result<()> {
        let game = match self.selected_game() {
            Some(g) if g.drs_profile.is_some() || g.recommendations.is_some() => g,
            _ => anyhow::bail!("No profile to export"),
        };

        let filename = format!(
            "{}.nip",
            game.name
                .chars()
                .map(|c| if c.is_alphanumeric() || c == ' ' { c } else { '_' })
                .collect::<String>()
        );

        let path = config::config_dir().join("exports");
        std::fs::create_dir_all(&path)?;
        let full_path = path.join(&filename);

        crate::export::export_nip(&[game], &full_path)?;
        Ok(())
    }

    /// Adjust the OPS quality tier for the selected game.
    /// delta > 0 = higher quality, delta < 0 = lower quality.
    pub fn adjust_ops_tier(&mut self, delta: i32) {
        let idx = self.selected_index;
        let list = self.active_list_mut();
        if let Some(g) = list.get_mut(idx) {
            if let Some(ref mut profile) = g.nvops_profile {
                let max = profile.tier_count().saturating_sub(1) as i32;
                let new = (profile.selected_pops as i32 + delta).clamp(0, max) as usize;
                if new != profile.selected_pops {
                    profile.selected_pops = new;
                    let bracket = profile.bracket_label();
                    self.status_message = format!(
                        "OPS tier {}/{} — {} │ {}",
                        new + 1,
                        profile.tier_count(),
                        bracket,
                        g.name
                    );
                }
            }
        }
    }

    /// Derive a best-guess executable name from a game name.
    fn game_exe(name: &str) -> String {
        let clean: String = name.chars()
            .filter(|c| c.is_alphanumeric() || c.is_ascii_whitespace())
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("");
        format!("{clean}.exe")
    }

    /// Set an RTSS FPS cap for the selected game (refresh_hz - 3 for G-Sync sweetspot).
    pub fn apply_rtss_for_selected(&mut self) {
        if !self.rtss.is_installed() {
            self.status_message = "RTSS not installed".to_string();
            return;
        }
        let (game_name, fps) = match self.selected_game() {
            Some(g) => {
                let fps = self.hw.as_ref()
                    .map(|h| crate::rtss::vrr_fps_limit(h.display_refresh_hz))
                    .unwrap_or(self._config.target_fps);
                (g.name.clone(), fps)
            }
            None => { self.status_message = "No game selected".to_string(); return; }
        };
        let exe = Self::game_exe(&game_name);
        match self.rtss.set_fps_limit(&exe, fps) {
            Ok(_) => {
                let idx = self.selected_index;
                if let Some(g) = self.active_list_mut().get_mut(idx) {
                    g.rtss_fps_limit = Some(fps);
                }
                self.status_message = format!("RTSS: {fps} FPS cap set for {game_name}");
            }
            Err(e) => self.status_message = format!("RTSS error: {e}"),
        }
    }

    /// Remove the RTSS FPS cap for the selected game.
    pub fn clear_rtss_for_selected(&mut self) {
        if !self.rtss.is_installed() {
            self.status_message = "RTSS not installed".to_string();
            return;
        }
        let game_name = match self.selected_game() {
            Some(g) => g.name.clone(),
            None => { self.status_message = "No game selected".to_string(); return; }
        };
        let exe = Self::game_exe(&game_name);
        match self.rtss.remove_fps_limit(&exe) {
            Ok(_) => {
                let idx = self.selected_index;
                if let Some(g) = self.active_list_mut().get_mut(idx) {
                    g.rtss_fps_limit = None;
                }
                self.status_message = format!("RTSS: cap cleared for {game_name}");
            }
            Err(e) => self.status_message = format!("RTSS error: {e}"),
        }
    }

    /// Apply an optimization preset to the selected game's OPS profile.
    pub fn apply_preset_to_selected(&mut self, preset: models::OptimizationPreset) {
        let idx = self.selected_index;
        let list = self.active_list_mut();
        if let Some(g) = list.get_mut(idx) {
            if let Some(ref mut profile) = g.nvops_profile {
                let new_pops = profile.pops_for_preset(preset);
                profile.selected_pops = new_pops;
                self.status_message = format!(
                    "Preset: {} │ tier {}/{} │ {}",
                    preset.label(),
                    new_pops + 1,
                    profile.tier_count(),
                    g.name,
                );
            }
        }
    }

    pub fn open_pcgw(&self) {
        if let Some(game) = self.selected_game() {
            if let Some(ref caps) = game.capabilities {
                if let Some(ref url) = caps.pcgw_url {
                    let _ = open::that(url);
                }
            }
        }
    }

    /// Inject the user's display resolution into all NVIDIA OPS metadata files
    /// so the NVIDIA App itself can pick it up.
    pub fn inject_resolution_to_nvidia(&mut self) {
        let display_res = self.resolved_display_res();
        let res_str = format!("{}x{}", display_res.0, display_res.1);
        self.status_message = format!("Injecting {res_str} into NVIDIA OPS metadata...");

        let result = self.nvops_index.inject_resolution(display_res);

        let mut parts = Vec::new();
        if result.patched > 0 {
            parts.push(format!("Patched {} games", result.patched));
        }
        if result.skipped_existing > 0 {
            parts.push(format!("{} already had {res_str}", result.skipped_existing));
        }
        if !result.errors.is_empty() {
            parts.push(format!("{} errors", result.errors.len()));
        }
        self.status_message = if parts.is_empty() {
            "No games to patch".into()
        } else {
            format!("Inject {res_str}: {}", parts.join(" │ "))
        };
    }
}
