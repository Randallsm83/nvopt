//! RTSS (RivaTuner Statistics Server) integration
//!
//! Manages RTSS application profiles for framerate limiting via
//! the Profiles directory (.cfg files per application).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub struct RtssManager {
    install_path: Option<PathBuf>,
    profiles_path: Option<PathBuf>,
}

impl Default for RtssManager {
    fn default() -> Self {
        Self { install_path: None, profiles_path: None }
    }
}

impl RtssManager {
    pub fn new() -> Self {
        let install_path = detect_rtss_path();
        let profiles_path = install_path.as_ref().map(|p| p.join("Profiles"));
        Self { install_path, profiles_path }
    }

    pub fn is_installed(&self) -> bool {
        self.install_path.is_some()
    }

    pub fn install_path(&self) -> Option<&PathBuf> {
        self.install_path.as_ref()
    }

    pub fn is_running(&self) -> bool {
        use std::process::Command;
        Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq RTSS.exe"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("RTSS.exe"))
            .unwrap_or(false)
    }

    pub fn list_profiles(&self) -> Result<Vec<RtssProfile>> {
        let dir = self.profiles_path.as_ref()
            .ok_or_else(|| anyhow::anyhow!("RTSS not installed"))?;

        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut profiles = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().map(|e| e == "cfg").unwrap_or(false) {
                if let Ok(p) = parse_profile(&path) {
                    profiles.push(p);
                }
            }
        }
        profiles.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(profiles)
    }

    pub fn get_profile(&self, name: &str) -> Option<RtssProfile> {
        self.list_profiles().ok()?.into_iter().find(|p| {
            let n = name.to_lowercase();
            p.name.to_lowercase().contains(&n) || p.executable.to_lowercase().contains(&n)
        })
    }

    /// Set (or update) the FPS limit for an executable. Creates the profile if absent.
    pub fn set_fps_limit(&self, executable: &str, fps_limit: u32) -> Result<()> {
        let dir = self.profiles_path.as_ref()
            .ok_or_else(|| anyhow::anyhow!("RTSS not installed"))?;

        std::fs::create_dir_all(dir)?;

        let stem = executable.trim_end_matches(".exe").replace(['/', '\\', ':'], "_");
        let path = dir.join(format!("{stem}.cfg"));

        let mut profile = if path.exists() {
            parse_profile(&path).unwrap_or_else(|_| RtssProfile {
                name: stem.clone(),
                executable: executable.to_string(),
                ..Default::default()
            })
        } else {
            RtssProfile {
                name: stem.clone(),
                executable: executable.to_string(),
                ..Default::default()
            }
        };

        profile.framerate_limit = Some(fps_limit);
        save_profile(&path, &profile)
    }

    pub fn remove_fps_limit(&self, executable: &str) -> Result<()> {
        self.set_fps_limit(executable, 0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RtssProfile {
    pub name: String,
    pub executable: String,
    pub framerate_limit: Option<u32>,
    pub scanline_sync: Option<i32>,
    pub osd_enabled: bool,
    pub show_fps: bool,
    pub show_frametime: bool,
}

impl RtssProfile {
    pub fn fps_display(&self) -> String {
        match self.framerate_limit {
            Some(0) | None => "Unlimited".to_string(),
            Some(fps) => format!("{fps} FPS"),
        }
    }
}

/// Calculate a G-Sync/FreeSync-friendly FPS cap: 3 below refresh rate.
pub fn vrr_fps_limit(refresh_hz: u32) -> u32 {
    refresh_hz.saturating_sub(3)
}

// ─── Internals ───

fn detect_rtss_path() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(r"C:\Program Files (x86)\RivaTuner Statistics Server"),
        PathBuf::from(r"C:\Program Files\RivaTuner Statistics Server"),
        PathBuf::from(r"C:\Program Files (x86)\MSI Afterburner\RTSS"),
    ];
    for p in &candidates {
        if p.join("RTSS.exe").exists() {
            return Some(p.clone());
        }
    }
    // Registry fallback
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for key_path in &[
        "SOFTWARE\\WOW6432Node\\Unwinder\\RTSS",
        "SOFTWARE\\Unwinder\\RTSS",
    ] {
        if let Ok(key) = hklm.open_subkey(key_path) {
        if let Ok(path) = key.get_value::<String, _>("InstallPath") {
                let pb = PathBuf::from(&path);
                if pb.exists() {
                    return Some(pb);
                }
            }
        }
    }
    None
}

fn parse_profile(path: &PathBuf) -> Result<RtssProfile> {
    let content = std::fs::read_to_string(path).context("read RTSS profile")?;
    let name = path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string();
    let mut p = RtssProfile { name, ..Default::default() };
    for line in content.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k.trim() {
                "AppName" | "Application" => p.executable = v.trim().trim_matches('"').to_string(),
                "FramerateLimit" | "FPSLimit" => p.framerate_limit = v.trim().parse().ok(),
                "ScanlineSync"   => p.scanline_sync = v.trim().parse().ok(),
                "EnableOSD"      => p.osd_enabled    = v.trim() == "1",
                "ShowFPS"        => p.show_fps        = v.trim() == "1",
                "ShowFrametime"  => p.show_frametime  = v.trim() == "1",
                _ => {}
            }
        }
    }
    Ok(p)
}

fn save_profile(path: &PathBuf, p: &RtssProfile) -> Result<()> {
    let mut s = format!("[{}]\nAppName={}\n", p.name, p.executable);
    if let Some(fps) = p.framerate_limit {
        s.push_str(&format!("FramerateLimit={fps}\n"));
    }
    if let Some(ss) = p.scanline_sync {
        s.push_str(&format!("ScanlineSync={ss}\n"));
    }
    s.push_str(&format!("EnableOSD={}\n", p.osd_enabled as u8));
    s.push_str(&format!("ShowFPS={}\n", p.show_fps as u8));
    s.push_str(&format!("ShowFrametime={}\n", p.show_frametime as u8));
    std::fs::write(path, s)?;
    Ok(())
}
