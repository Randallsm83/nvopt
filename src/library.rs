use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::AppConfig;
use crate::models::{Game, GamePlatform};

/// Detect all installed Steam games
pub fn detect_steam_games(extra_paths: &[String]) -> Result<Vec<Game>> {
    let mut games = Vec::new();
    let library_paths = find_steam_libraries(extra_paths)?;

    for lib_path in &library_paths {
        let steamapps = lib_path.join("steamapps");
        if !steamapps.exists() {
            continue;
        }

        // Read all appmanifest files
        let entries = std::fs::read_dir(&steamapps).with_context(|| {
            format!("Failed to read Steam library: {}", steamapps.display())
        })?;

        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with("appmanifest_") && name.ends_with(".acf") {
                if let Ok(game) = parse_appmanifest(&path) {
                    games.push(game);
                }
            }
        }
    }

    // Deduplicate by app_id
    games.sort_by_key(|g| g.steam_app_id.unwrap_or(0));
    games.dedup_by_key(|g| g.steam_app_id.unwrap_or(0));
    // Sort by name
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    Ok(games)
}

/// Find Steam library folders from registry + libraryfolders.vdf
fn find_steam_libraries(extra_paths: &[String]) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();

    // Try registry first
    if let Ok(steam_path) = get_steam_path_from_registry() {
        paths.push(PathBuf::from(&steam_path));

        // Parse libraryfolders.vdf for additional libraries
        let vdf_path = PathBuf::from(&steam_path)
            .join("steamapps")
            .join("libraryfolders.vdf");
        if vdf_path.exists() {
            if let Ok(lib_paths) = parse_libraryfolders_vdf(&vdf_path) {
                for p in lib_paths {
                    let pb = PathBuf::from(&p);
                    if pb.exists() && !paths.contains(&pb) {
                        paths.push(pb);
                    }
                }
            }
        }
    }

    // Add user-specified paths
    for p in extra_paths {
        let pb = PathBuf::from(p);
        if pb.exists() && !paths.contains(&pb) {
            paths.push(pb);
        }
    }

    Ok(paths)
}

fn get_steam_path_from_registry() -> Result<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let steam_key = hkcu.open_subkey("SOFTWARE\\Valve\\Steam")?;
    let path: String = steam_key.get_value("SteamPath")?;
    Ok(path.replace('/', "\\"))
}

/// Parse Valve's VDF format (simplified key-value parser)
fn parse_libraryfolders_vdf(path: &Path) -> Result<Vec<String>> {
    let contents = std::fs::read_to_string(path)?;
    let mut paths = Vec::new();

    // Simple line-by-line parser for the "path" keys
    for line in contents.lines() {
        let trimmed = line.trim().trim_matches('\t');
        if let Some(rest) = trimmed.strip_prefix("\"path\"") {
            let val = rest.trim().trim_matches('"').replace("\\\\", "\\");
            if !val.is_empty() {
                paths.push(val);
            }
        }
    }

    Ok(paths)
}

/// Parse a single appmanifest_XXXXX.acf file
fn parse_appmanifest(path: &Path) -> Result<Game> {
    let contents = std::fs::read_to_string(path)?;
    let kv = parse_simple_vdf(&contents);

    let app_id: u32 = kv
        .get("appid")
        .context("Missing appid in manifest")?
        .parse()
        .context("Invalid appid")?;

    let name = kv
        .get("name")
        .cloned()
        .unwrap_or_else(|| format!("Unknown ({})", app_id));

    let install_dir = kv.get("installdir").cloned();
    let install_path = install_dir.map(|dir| {
        path.parent()
            .unwrap_or(Path::new("."))
            .join("common")
            .join(dir)
            .to_string_lossy()
            .to_string()
    });

    // Skip Steamworks redistributable (228980) and other tools
    let state: u32 = kv
        .get("StateFlags")
        .or_else(|| kv.get("stateflags"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    if app_id == 228980 {
        anyhow::bail!("Skipping Steamworks Common Redistributables");
    }

    Ok(Game {
        name,
        steam_app_id: Some(app_id),
        platform: GamePlatform::Steam,
        install_path,
        installed: state & 4 != 0 || state == 0, // StateFlags 4 = fully installed
        pinned: false,
        capabilities: None,
        recommendations: None,
        drs_profile: None,
        nvops_profile: None,
        rtss_fps_limit: None,
        ls_profile_title: None,
    })
}

// ─── Multi-launcher detection ───

/// Detect all installed games across Steam, Epic, and GOG.
pub fn detect_all_games(config: &AppConfig) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();

    // Steam
    games.extend(
        detect_steam_games(&config.steam_paths).unwrap_or_default()
    );

    // Epic
    games.extend(detect_epic_games(&config.epic_paths));

    // GOG
    games.extend(detect_gog_games(&config.gog_paths));

    // Deduplicate by name (lowercased)
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    games.dedup_by(|a, b| a.name.to_lowercase() == b.name.to_lowercase());
    games
}

/// Detect installed Epic Games Store titles via ProgramData manifest files.
pub fn detect_epic_games(extra_paths: &[String]) -> Vec<Game> {
    let program_data = std::env::var("ProgramData")
        .unwrap_or_else(|_| r"C:\ProgramData".to_string());
    let mut manifests_dirs = vec![
        PathBuf::from(&program_data)
            .join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests"),
    ];
    for p in extra_paths {
        manifests_dirs.push(PathBuf::from(p));
    }

    let mut games = Vec::new();
    for dir in &manifests_dirs {
        if !dir.exists() { continue; }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if path.extension().map(|e| e == "item").unwrap_or(false) {
                    if let Ok(name) = parse_epic_manifest_name(&path) {
                        if !name.is_empty() {
                            games.push(Game {
                                name,
                                steam_app_id: None,
                                platform: GamePlatform::Epic,
                                install_path: None,
                                installed: true,
                                pinned: false,
                                capabilities: None,
                                recommendations: None,
                                drs_profile: None,
                                nvops_profile: None,
                                rtss_fps_limit: None,
                                ls_profile_title: None,
                            });
                        }
                    }
                }
            }
        }
    }
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    games
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicManifest {
    display_name: String,
    #[serde(default)]
    b_is_application: bool,
}

fn parse_epic_manifest_name(path: &Path) -> Result<String> {
    let content = std::fs::read_to_string(path)?;
    let m: EpicManifest = serde_json::from_str(&content)?;
    if !m.b_is_application {
        Ok(m.display_name)
    } else {
        Ok(String::new()) // skip non-game apps
    }
}

/// Detect GOG Galaxy installed games via goggame-*.info files.
pub fn detect_gog_games(extra_paths: &[String]) -> Vec<Game> {
    let mut scan_dirs: Vec<PathBuf> = extra_paths
        .iter().map(PathBuf::from).collect();

    // Try GOG Galaxy config for library path
    if let Some(local) = dirs::data_local_dir() {
        let cfg = local.join("GOG.com").join("Galaxy").join("Configuration").join("config.json");
        if let Ok(content) = std::fs::read_to_string(&cfg) {
            #[derive(serde::Deserialize)]
            struct GogCfg { #[serde(rename = "libraryPath")] library_path: Option<String> }
            if let Ok(c) = serde_json::from_str::<GogCfg>(&content) {
                if let Some(p) = c.library_path { scan_dirs.push(PathBuf::from(p)); }
            }
        }
    }
    // Default GOG library folder
    let default = PathBuf::from(r"C:\GOG Games");
    if default.exists() { scan_dirs.push(default); }

    let mut games = Vec::new();
    for dir in &scan_dirs {
        if !dir.exists() { continue; }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let game_dir = entry.path();
                if !game_dir.is_dir() { continue; }
                if let Ok(sub) = std::fs::read_dir(&game_dir) {
                    for info_entry in sub.filter_map(|e| e.ok()) {
                        let info_path = info_entry.path();
                        let fname = info_path.file_name()
                            .and_then(|n| n.to_str()).unwrap_or("");
                        if fname.starts_with("goggame-") && fname.ends_with(".info") {
                            if let Ok(name) = parse_gog_info_name(&info_path) {
                                if !name.is_empty() {
                                    games.push(Game {
                                        name,
                                        steam_app_id: None,
                                        platform: GamePlatform::Gog,
                                        install_path: Some(game_dir.to_string_lossy().to_string()),
                                        installed: true,
                                        pinned: false,
                                        capabilities: None,
                                        recommendations: None,
                                        drs_profile: None,
                                        nvops_profile: None,
                                        rtss_fps_limit: None,
                                        ls_profile_title: None,
                                    });
                                }
                            }
                            break; // one .info per game dir
                        }
                    }
                }
            }
        }
    }
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    games
}

#[derive(serde::Deserialize)]
struct GogGameInfo { name: String }

fn parse_gog_info_name(path: &Path) -> Result<String> {
    let content = std::fs::read_to_string(path)?;
    let info: GogGameInfo = serde_json::from_str(&content)?;
    Ok(info.name)
}

/// Minimal VDF/ACF key-value parser (flat, no nesting)
fn parse_simple_vdf(contents: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();

    for line in contents.lines() {
        let trimmed = line.trim().trim_matches('\t');
        // Match lines like: "key"		"value"
        let parts: Vec<&str> = trimmed.splitn(2, '"').collect::<Vec<_>>();
        if parts.len() < 2 {
            continue;
        }

        // Re-parse properly: find all quoted strings
        let quoted: Vec<&str> = trimmed
            .split('"')
            .enumerate()
            .filter_map(|(i, s)| if i % 2 == 1 { Some(s) } else { None })
            .collect();

        if quoted.len() == 2 {
            map.insert(quoted[0].to_lowercase(), quoted[1].to_string());
        }
    }

    map
}
