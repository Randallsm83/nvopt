//! Lossless Scaling profile management
//!
//! Reads and writes per-game profiles from:
//!   %LOCALAPPDATA%\Lossless Scaling\Settings.xml

use anyhow::{Context, Result};
use quick_xml::de::from_str;
use quick_xml::se::to_string;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub struct LosslessScaling {
    settings_path: PathBuf,
    install_path: Option<PathBuf>,
}

impl LosslessScaling {
    pub fn new() -> Result<Self> {
        let local = std::env::var("LOCALAPPDATA")
            .context("LOCALAPPDATA not set")?;
        let settings_path = PathBuf::from(local)
            .join("Lossless Scaling")
            .join("Settings.xml");
        let install_path = detect_ls_install_path();
        Ok(Self { settings_path, install_path })
    }

    pub fn settings_path(&self) -> &PathBuf { &self.settings_path }
    pub fn install_path(&self) -> Option<&PathBuf> { self.install_path.as_ref() }
    pub fn has_settings(&self) -> bool { self.settings_path.exists() }

    pub fn list_profiles(&self) -> Result<Vec<LsProfile>> {
        Ok(self.load_settings()?.game_profiles.profiles)
    }

    pub fn get_profile(&self, game_name: &str) -> Result<Option<LsProfile>> {
        let search = game_name.to_lowercase();
        Ok(self.list_profiles()?.into_iter().find(|p| {
            p.title.to_lowercase().contains(&search)
                || p.path.as_ref()
                    .map(|pa| pa.to_lowercase().contains(&search))
                    .unwrap_or(false)
        }))
    }

    pub fn save_profile(&self, profile: LsProfile) -> Result<()> {
        let mut settings = self.load_settings()?;
        if let Some(existing) = settings.game_profiles.profiles.iter_mut()
            .find(|p| p.title == profile.title)
        {
            *existing = profile;
        } else {
            settings.game_profiles.profiles.push(profile);
        }
        self.save_settings(&settings)
    }

    pub fn calculate_output_fps(base_fps: u32, multiplier: LsfgMultiplier) -> u32 {
        base_fps * multiplier.value()
    }

    pub fn calculate_base_fps(target_fps: u32, multiplier: LsfgMultiplier) -> u32 {
        target_fps / multiplier.value()
    }

    fn load_settings(&self) -> Result<LsSettings> {
        if !self.settings_path.exists() {
            return Ok(LsSettings::default());
        }
        let content = std::fs::read_to_string(&self.settings_path)
            .context("read Lossless Scaling settings")?;
        from_str(&content).context("parse Lossless Scaling settings")
    }

    fn save_settings(&self, settings: &LsSettings) -> Result<()> {
        if let Some(p) = self.settings_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let xml = to_string(settings).context("serialize LS settings")?;
        std::fs::write(&self.settings_path,
            format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{xml}"))?;
        Ok(())
    }
}

// ─── Settings XML structures ───

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename = "Settings")]
pub struct LsSettings {
    #[serde(rename = "GameProfiles", default)]
    pub game_profiles: GameProfiles,
    // other global fields not needed for profile management
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GameProfiles {
    #[serde(rename = "Profile", default)]
    pub profiles: Vec<LsProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LsProfile {
    #[serde(rename = "Title")]
    pub title: String,

    #[serde(rename = "Path", skip_serializing_if = "Option::is_none", default)]
    pub path: Option<String>,

    #[serde(rename = "FrameGeneration", default)]
    pub frame_generation: String,

    #[serde(rename = "LSFG3Mode1", default)]
    pub lsfg3_mode: String,

    #[serde(rename = "LSFG3Multiplier", default)]
    pub lsfg3_multiplier: u32,

    #[serde(rename = "LSFG3Target", default)]
    pub lsfg3_target: u32,

    #[serde(rename = "LSFGFlowScale", default)]
    pub lsfg_flow_scale: u32,

    #[serde(rename = "ScalingType", default)]
    pub scaling_type: String,

    #[serde(rename = "CaptureApi", default)]
    pub capture_api: String,

    #[serde(rename = "QueueTarget", default)]
    pub queue_target: u32,
}

impl Default for LsProfile {
    fn default() -> Self {
        Self {
            title: String::new(),
            path: None,
            frame_generation: "LSFG3".to_string(),
            lsfg3_mode: "FIXED".to_string(),
            lsfg3_multiplier: 2,
            lsfg3_target: 60,
            lsfg_flow_scale: 90,
            scaling_type: "LS1".to_string(),
            capture_api: "WGC".to_string(),
            queue_target: 0,
        }
    }
}

impl LsProfile {
    pub fn display_summary(&self) -> String {
        if self.frame_generation == "Off" {
            "Frame Gen: Off".to_string()
        } else {
            format!(
                "{} {}x @ {} FPS ({})",
                self.frame_generation,
                self.lsfg3_multiplier,
                self.lsfg3_target,
                self.lsfg3_mode
            )
        }
    }
}

// ─── Enums ───

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LsfgMultiplier { #[default] X2, X3, X4 }

impl LsfgMultiplier {
    pub fn value(self) -> u32 {
        match self { Self::X2 => 2, Self::X3 => 3, Self::X4 => 4 }
    }
    pub fn from_u32(v: u32) -> Self {
        match v { 3 => Self::X3, 4 => Self::X4, _ => Self::X2 }
    }
}

// ─── LSFG recommendation ───

pub struct LsRecommendation {
    pub should_use: bool,
    pub reason: String,
    pub profile: LsProfile,
}

pub fn recommend_lsfg(native_fps: u32, target_fps: u32, has_native_fg: bool) -> LsRecommendation {
    if has_native_fg {
        return LsRecommendation {
            should_use: false,
            reason: "Game has native frame generation (DLSS 3 / FSR 3)".into(),
            profile: LsProfile::default(),
        };
    }
    for (multiplier, base_needed) in [
        (LsfgMultiplier::X2, target_fps as f32 / 2.0),
        (LsfgMultiplier::X3, target_fps as f32 / 3.0),
        (LsfgMultiplier::X4, target_fps as f32 / 4.0),
    ] {
        if native_fps as f32 >= base_needed * 0.9 && native_fps < target_fps && base_needed >= 30.0 {
            let mut p = LsProfile::default();
            p.frame_generation = "LSFG3".into();
            p.lsfg3_mode = "FIXED".into();
            p.lsfg3_multiplier = multiplier.value();
            p.lsfg3_target = target_fps;
            return LsRecommendation {
                should_use: true,
                reason: format!(
                    "Cap game at {} FPS, LSFG {}x will output ~{} FPS",
                    base_needed.round() as u32, multiplier.value(),
                    (base_needed * multiplier.value() as f32).round() as u32
                ),
                profile: p,
            };
        }
    }
    LsRecommendation {
        should_use: false,
        reason: if native_fps >= target_fps {
            format!("Native FPS ({native_fps}) meets target ({target_fps})")
        } else {
            format!("Native FPS ({native_fps}) too low for effective LSFG")
        },
        profile: LsProfile::default(),
    }
}

// ─── Steam path detection (via winreg) ───

fn detect_ls_install_path() -> Option<PathBuf> {
    let steam = get_steam_path().ok()?;
    let vdf = steam.join("steamapps").join("libraryfolders.vdf");
    let mut libs = vec![steam.join("steamapps")];
    if let Ok(content) = std::fs::read_to_string(&vdf) {
        for line in content.lines() {
            if line.contains("\"path\"") {
                let parts: Vec<&str> = line.split('"').collect();
                if parts.len() >= 4 {
                    let p = PathBuf::from(parts[3].replace("\\\\", "\\")).join("steamapps");
                    libs.push(p);
                }
            }
        }
    }
    for lib in libs {
        let ls = lib.join("common").join("Lossless Scaling");
        if ls.exists() { return Some(ls); }
    }
    None
}

fn get_steam_path() -> Result<PathBuf> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey("SOFTWARE\\Valve\\Steam") {
        if let Ok(path) = key.get_value::<String, _>("SteamPath") {
            return Ok(PathBuf::from(path.replace('/', "\\").to_string()));
        }
    }
    for p in &[
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
    ] {
        if p.exists() { return Ok(p.clone()); }
    }
    anyhow::bail!("Steam not found")
}
