use serde::{Deserialize, Serialize};

/// Detected hardware profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub gpu_name: String,
    pub gpu_vram_mb: u32,
    pub driver_version: String,
    pub cpu_name: String,
    pub ram_total_mb: u64,
    pub display_resolution: (u32, u32),
    pub display_refresh_hz: u32,
    pub gpu_tier: GpuTier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuTier {
    /// RTX 5090, 5080
    Ultra,
    /// RTX 5070 Ti, 4090, 4080
    High,
    /// RTX 5070, 4070 Ti, 4070
    Mid,
    /// RTX 4060 Ti, 4060, 3070
    Entry,
    /// Anything older/lower
    Low,
}

impl GpuTier {
    pub fn from_gpu_name(name: &str, vram_mb: u32) -> Self {
        let name_upper = name.to_uppercase();
        if name_upper.contains("5090") || name_upper.contains("5080") {
            GpuTier::Ultra
        } else if name_upper.contains("5070 TI")
            || name_upper.contains("4090")
            || name_upper.contains("4080")
        {
            GpuTier::High
        } else if name_upper.contains("5070")
            || name_upper.contains("4070")
            || name_upper.contains("3080")
        {
            GpuTier::Mid
        } else if name_upper.contains("4060")
            || name_upper.contains("3070")
            || name_upper.contains("3060")
        {
            GpuTier::Entry
        } else if vram_mb >= 12000 {
            GpuTier::Mid
        } else if vram_mb >= 8000 {
            GpuTier::Entry
        } else {
            GpuTier::Low
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            GpuTier::Ultra => "Ultra",
            GpuTier::High => "High",
            GpuTier::Mid => "Mid",
            GpuTier::Entry => "Entry",
            GpuTier::Low => "Low",
        }
    }

    /// Multiplier applied to NVIDIA's `target_fps` to estimate actual expected FPS
    /// for this GPU class. NVIDIA targets playability (often 60fps); real hardware
    /// typically far exceeds that.
    pub fn fps_multiplier(&self) -> f64 {
        match self {
            GpuTier::Ultra => 3.5,
            GpuTier::High => 2.5,
            GpuTier::Mid => 1.8,
            GpuTier::Entry => 1.3,
            GpuTier::Low => 1.0,
        }
    }
}

// ─── Optimization presets (Cortex-style) ───

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptimizationPreset {
    /// Lowest quality, highest FPS. Best for competitive multiplayer.
    Competitive,
    /// Slightly below recommended quality for a FPS boost.
    Performance,
    /// NVIDIA-recommended for your resolution. Hits target FPS.
    Balanced,
    /// Higher quality than recommended. Lower FPS.
    Quality,
}

impl OptimizationPreset {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Competitive => "Competitive",
            Self::Performance => "Performance",
            Self::Balanced => "Balanced",
            Self::Quality => "Quality",
        }
    }

    pub fn all() -> [OptimizationPreset; 4] {
        [Self::Competitive, Self::Performance, Self::Balanced, Self::Quality]
    }
}

/// A game from any source
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    pub steam_app_id: Option<u32>,
    pub platform: GamePlatform,
    pub install_path: Option<String>,
    pub installed: bool,
    pub pinned: bool,
    pub capabilities: Option<GameCapabilities>,
    // Old generic in-game recommendations (kept for compatibility until full pivot completes)
    pub recommendations: Option<RecommendedSettings>,
    // Driver settings template (generic). Not read from the NVIDIA driver's actual per-game profile.
    pub drs_profile: Option<DrsProfile>,
    /// NVIDIA OPS (Optimal Playable Settings) read from on-disk NvBackend data
    pub nvops_profile: Option<NvOpsProfile>,
    /// RTSS FPS limit currently set for this game (None = not set / unknown)
    pub rtss_fps_limit: Option<u32>,
    /// Lossless Scaling profile title if a matching profile exists
    pub ls_profile_title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GamePlatform {
    Steam,
    Epic,
    Gog,
    Ea,
    Xbox,
    Other,
}

impl GamePlatform {
    pub fn icon(&self) -> &'static str {
        match self {
            GamePlatform::Steam => "󰓓",
            GamePlatform::Epic => "",
            GamePlatform::Gog => "󰊗",
            GamePlatform::Ea  => "󰊠",
            GamePlatform::Xbox => "󰺾",
            GamePlatform::Other => "",
        }
    }
}

/// Capabilities fetched from PCGamingWiki
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameCapabilities {
    pub page_name: String,
    pub developers: Option<String>,
    pub supports_4k: Option<bool>,
    pub supports_hdr: Option<bool>,
    pub supports_ultrawide: Option<bool>,
    pub supports_dlss: Option<bool>,
    pub supports_fsr: Option<bool>,
    pub supports_ray_tracing: Option<bool>,
    pub supports_frame_gen: Option<bool>,
    pub graphics_api: Option<String>,
    pub pcgw_url: Option<String>,
}

/// DRS (driver) setting entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrsSetting {
    pub id: u32,
    pub name: String,
    pub value: u32,
    pub value_name: Option<String>,
}

/// A DRS profile is a list of concrete NVAPI settings to apply
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrsProfile {
    pub settings: Vec<DrsSetting>,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Recommended in-game settings (legacy)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecommendedSettings {
    pub overall_preset: SettingLevel,
    pub resolution_scale: ResolutionScale,
    pub texture_quality: SettingLevel,
    pub shadow_quality: SettingLevel,
    pub ray_tracing: RtRecommendation,
    pub anti_aliasing: AaRecommendation,
    pub upscaling: UpscaleRecommendation,
    pub frame_gen: bool,
    pub vsync: bool,
    pub max_fps: Option<u32>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingLevel {
    Ultra,
    High,
    Medium,
    Low,
    Off,
}

impl std::fmt::Display for SettingLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettingLevel::Ultra => write!(f, "Ultra"),
            SettingLevel::High => write!(f, "High"),
            SettingLevel::Medium => write!(f, "Medium"),
            SettingLevel::Low => write!(f, "Low"),
            SettingLevel::Off => write!(f, "Off"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ResolutionScale {
    Native,
    /// e.g. "DLSS Quality" or "FSR Quality"
    Upscaled(String),
}

impl std::fmt::Display for ResolutionScale {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResolutionScale::Native => write!(f, "Native"),
            ResolutionScale::Upscaled(method) => write!(f, "{method}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RtRecommendation {
    Off,
    On(SettingLevel),
}

impl std::fmt::Display for RtRecommendation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RtRecommendation::Off => write!(f, "Off"),
            RtRecommendation::On(level) => write!(f, "{level}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AaRecommendation {
    Off,
    Method(String),
}

impl std::fmt::Display for AaRecommendation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AaRecommendation::Off => write!(f, "Off"),
            AaRecommendation::Method(m) => write!(f, "{m}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum UpscaleRecommendation {
    None,
    Dlss(String),
    Fsr(String),
}

impl std::fmt::Display for UpscaleRecommendation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpscaleRecommendation::None => write!(f, "None"),
            UpscaleRecommendation::Dlss(mode) => write!(f, "DLSS {mode}"),
            UpscaleRecommendation::Fsr(mode) => write!(f, "FSR {mode}"),
        }
    }
}

// ─── NVIDIA OPS (Optimal Playable Settings) from on-disk NvBackend data ───

/// A single named in-game setting and its recommended value from NVIDIA OPS
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NvOpsSetting {
    pub name: String,
    pub value: String,
}

/// An OPS profile parsed from NvBackend/Recommendations/<game>/
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NvOpsProfile {
    /// Snake-case game identifier used by NVIDIA (e.g. "divinity_original_sin_2_definitive_edition")
    pub nvidia_game_id: String,
    /// Available setting definitions (ordered list of setting names and their types)
    pub setting_names: Vec<String>,
    /// All quality tiers (pops 1 = lowest, last = highest). Each tier is a vec of values
    /// parallel to `setting_names`.
    pub tiers: Vec<Vec<String>>,
    /// Resolution → pops index mapping from NVIDIA's metadata
    pub resolution_map: Vec<(String, usize)>,
    /// The pops index chosen for this user (0-based into `tiers`)
    pub selected_pops: usize,
    /// Which resolution was used to pick the pops level (or "fallback" note)
    pub resolution_source: String,
    /// Target FPS from NVIDIA's OPS metadata (e.g. 40 or 60)
    pub target_fps: Option<u32>,
    /// The pops index NVIDIA auto-selected for the user's resolution.
    /// Set once at load time; never mutated by tier/preset adjustments.
    /// `Balanced` always maps back to this value.
    pub nvidia_recommended_pops: usize,
}

impl NvOpsProfile {
    /// Get the recommended settings at the selected pops level
    pub fn recommended_settings(&self) -> Vec<NvOpsSetting> {
        let tier = match self.tiers.get(self.selected_pops) {
            Some(t) => t,
            None => return Vec::new(),
        };
        self.setting_names
            .iter()
            .zip(tier.iter())
            .map(|(name, value)| NvOpsSetting {
                name: name.clone(),
                value: value.clone(),
            })
            .collect()
    }

    /// Total number of quality tiers
    pub fn tier_count(&self) -> usize {
        self.tiers.len()
    }

    /// Return a human-readable label for the resolution bracket the given pops falls in.
    /// Uses the resolution_map to find which resolution brackets bound the current tier.
    /// E.g. "≈ 4K quality" or "between 4K and 8K".
    pub fn bracket_label_for(&self, pops_0based: usize) -> String {
        if self.resolution_map.is_empty() {
            return String::new();
        }

        // Sort brackets by pops index (ascending = more demanding / lower quality)
        let mut brackets: Vec<(&str, usize)> = self
            .resolution_map
            .iter()
            .map(|(res, idx)| (res.as_str(), *idx))
            .collect();
        brackets.sort_by_key(|(_, idx)| *idx);
        brackets.dedup_by_key(|(_, idx)| *idx);

        // Find where pops_0based falls among the brackets
        let mut lower: Option<&str> = None; // bracket with highest pops ≤ ours (easier)
        let mut upper: Option<&str> = None; // bracket with lowest pops ≥ ours (harder)

        for &(res, idx) in &brackets {
            if idx <= pops_0based {
                lower = Some(res);
            }
            if idx >= pops_0based && upper.is_none() {
                upper = Some(res);
            }
        }

        let to_label = |res: &str| -> String {
            match res {
                r if r.starts_with("7680x4320") => "8K".into(),
                r if r.starts_with("3840x2160") || r.starts_with("3840x2400") => "4K".into(),
                r if r.starts_with("3440x1440") => "UWQHD".into(),
                r if r.starts_with("2560x1440") || r.starts_with("2560x1600") => "QHD".into(),
                r if r.starts_with("2560x1080") => "UW-FHD".into(),
                r if r.starts_with("1920x1200") || r.starts_with("1920x1080") => "FHD".into(),
                _ => res.to_string(),
            }
        };

        match (upper, lower) {
            (Some(u), Some(l)) if u == l => format!("≈ {} quality", to_label(u)),
            (Some(u), Some(l)) => {
                let ul = to_label(u);
                let ll = to_label(l);
                if ul == ll {
                    format!("≈ {} quality", ul)
                } else {
                    format!("between {} and {}", ll, ul)
                }
            }
            (Some(u), None) => format!("≥ {} quality", to_label(u)),
            (None, Some(l)) => format!("≤ {} quality", to_label(l)),
            (None, None) => String::new(),
        }
    }

    // ─── Preset helpers ───

    /// Pops index for a given preset, offset from `nvidia_recommended_pops`.
    /// Step size = tier_count / 5 (clamped to at least 1).
    /// Competitive = rec - 2*step (lower quality, more FPS)
    /// Quality     = rec + 1*step (higher quality, less FPS)
    pub fn pops_for_preset(&self, preset: OptimizationPreset) -> usize {
        let n = self.tier_count();
        let rec = self.nvidia_recommended_pops;
        let max = n.saturating_sub(1);
        let step = (n / 5).max(1);
        match preset {
            OptimizationPreset::Competitive => rec.saturating_sub(step * 2),
            OptimizationPreset::Performance => rec.saturating_sub(step),
            OptimizationPreset::Balanced    => rec,
            OptimizationPreset::Quality     => (rec + step).min(max),
        }
    }

    /// The preset that best matches `selected_pops`.
    pub fn current_preset(&self) -> OptimizationPreset {
        OptimizationPreset::all()
            .into_iter()
            .min_by_key(|&p| {
                let pp = self.pops_for_preset(p) as i64;
                (self.selected_pops as i64 - pp).unsigned_abs()
            })
            .unwrap_or(OptimizationPreset::Balanced)
    }

    /// Estimate FPS and ±uncertainty for a given pops level.
    /// `base_fps` should already be scaled by `GpuTier::fps_multiplier()`.
    /// Returns `(fps, uncertainty)`.
    pub fn estimate_fps(&self, pops: usize, base_fps: u32) -> (u32, u32) {
        if base_fps == 0 {
            return (0, 0);
        }
        let n = self.tier_count().max(1) as f64;
        let rec = self.nvidia_recommended_pops as i64;
        let tier_diff = pops as i64 - rec;
        // Percentage FPS change per tier step.
        // Fewer tiers → each step is more impactful.
        let pct_per_tier = (30.0 / n).clamp(0.5, 3.0);
        // Lower pops = lower quality = higher FPS, so negate tier_diff.
        let fps_factor = (1.0 - tier_diff as f64 * pct_per_tier / 100.0).clamp(0.5, 2.0);
        let fps = (base_fps as f64 * fps_factor).round() as u32;
        let unc = ((fps as f64 * 0.05).round() as u32).max(5);
        (fps, unc)
    }

    /// Bracket label for the currently selected pops.
    pub fn bracket_label(&self) -> String {
        self.bracket_label_for(self.selected_pops)
    }
}

/// Watchlist entry for non-installed games
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchlistEntry {
    pub name: String,
    pub steam_app_id: Option<u32>,
}
