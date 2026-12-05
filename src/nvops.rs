//! Read NVIDIA's on-disk OPS (Optimal Playable Settings) from NvBackend/Recommendations.
//!
//! The NVIDIA App stores per-game optimization profiles at:
//!   %LOCALAPPDATA%\NVIDIA Corporation\NVIDIA App\NvBackend\Recommendations\<game_id>\
//!
//! Each game directory contains:
//!   - profiles_metadata.json  → which profile hash is current ("ce" field)
//!   - <hash>/regular/metadata.json → resolution→pops index mapping for this GPU
//!   - <hash>/regular/pops.pub.tsv  → JSON with settings definitions and quality tiers
//!
//! This module parses all of that and picks the best pops level for the user's
//! display resolution, with intelligent fallback for non-standard resolutions
//! (e.g. 7680x2160 super-ultrawide).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::models::NvOpsProfile;

// ─── On-disk JSON structures ───

#[derive(Debug, Deserialize)]
struct ProfilesMetadata {
    /// Current "curated edition" hash
    ce: String,
    #[allow(dead_code)]
    ue: Option<String>,
}

/// The metadata.json inside a profile hash directory (or its `regular` subdirectory).
/// Contains resolution→pops mappings for this GPU.
#[derive(Debug, Deserialize)]
struct ProfileMetadata {
    regular: Option<RegularBlock>,
    regular_rtx: Option<RegularBlock>,
}

#[derive(Debug, Deserialize)]
struct RegularBlock {
    #[allow(dead_code)]
    version: Option<String>,
    ops: Option<Vec<OpsEntry>>,
    #[allow(dead_code)]
    pops: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
struct OpsEntry {
    resolution: String,
    pops: usize,
    #[allow(dead_code)]
    rate: Option<u32>,
    #[allow(dead_code)]
    #[serde(rename = "belowMinSpec")]
    below_min_spec: Option<bool>,
}

/// The pops.pub.tsv file (despite the name, it's JSON).
#[derive(Debug, Deserialize)]
struct PopsFile {
    settings: Vec<HashMap<String, SettingDef>>,
    pops: Vec<PopsTier>,
}

#[derive(Debug, Deserialize)]
struct SettingDef {
    #[allow(dead_code)]
    r#type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PopsTier {
    values: HashMap<String, String>,
}

// ─── Public API ───

/// Index of all NVIDIA OPS game directories found on disk.
/// Keys are the snake_case game identifiers, values are the directory paths.
#[derive(Debug, Clone)]
pub struct NvOpsIndex {
    /// game_id → path to the game's Recommendations directory
    pub games: HashMap<String, PathBuf>,
}

impl NvOpsIndex {
    /// Scan the NvBackend/Recommendations directory and build an index.
    pub fn scan() -> Self {
        let recs_dir = nvbackend_recommendations_dir();
        let mut games = HashMap::new();

        if let Some(dir) = recs_dir {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        let name = entry.file_name().to_string_lossy().to_string();
                        games.insert(name, entry.path());
                    }
                }
            }
        }

        Self { games }
    }

    /// Try to find a matching NVIDIA game ID for a given game name.
    /// Converts the game name to a normalized form and checks against known IDs.
    pub fn find_game_id(&self, game_name: &str) -> Option<String> {
        let normalized = normalize_game_name(game_name);

        // Exact match first
        if self.games.contains_key(&normalized) {
            return Some(normalized);
        }

        // Fuzzy: check if any key contains or is contained by the normalized name
        let mut best_match: Option<(&str, usize)> = None;
        for key in self.games.keys() {
            // Score by longest common subsequence-ish: how much of the key appears in normalized
            if normalized.contains(key.as_str()) || key.contains(normalized.as_str()) {
                let score = key.len().min(normalized.len());
                if best_match.map_or(true, |(_, s)| score > s) {
                    best_match = Some((key.as_str(), score));
                }
            }
        }

        // Also try token-based matching for cases like
        // "The Witcher 3: Wild Hunt" → "the_witcher_3"
        if best_match.is_none() {
            let norm_tokens: Vec<&str> = normalized.split('_').filter(|t| !t.is_empty()).collect();
            for key in self.games.keys() {
                let key_tokens: Vec<&str> = key.split('_').filter(|t| !t.is_empty()).collect();
                let matching = norm_tokens
                    .iter()
                    .filter(|t| key_tokens.contains(t))
                    .count();
                // Require at least 2 matching tokens and >50% overlap
                if matching >= 2 && matching * 2 >= key_tokens.len() {
                    let score = matching;
                    if best_match.map_or(true, |(_, s)| score > s) {
                        best_match = Some((key.as_str(), score));
                    }
                }
            }
        }

        best_match.map(|(k, _)| k.to_string())
    }

    /// Load the full OPS profile for a game, selecting the best pops level
    /// for the given display resolution.
    pub fn load_profile(
        &self,
        game_id: &str,
        display_res: (u32, u32),
    ) -> Result<NvOpsProfile> {
        let game_dir = self
            .games
            .get(game_id)
            .context(format!("No OPS data for game: {game_id}"))?;

        // 1. Read profiles_metadata.json
        let profiles_meta_path = game_dir.join("profiles_metadata.json");
        let profiles_meta: ProfilesMetadata = read_json(&profiles_meta_path)
            .context("Failed to read profiles_metadata.json")?;

        let hash = &profiles_meta.ce;
        let hash_dir = game_dir.join(hash);

        // 2. Read the resolution→pops mapping from metadata.json
        // Try <hash>/regular/metadata.json first, then <hash>/metadata.json
        let (ops_entries, pops_path) = load_ops_and_pops_path(&hash_dir)?;

        // 3. Read pops.pub.tsv (JSON)
        let pops_file: PopsFile =
            read_json(&pops_path).context("Failed to read pops.pub.tsv")?;

        // 4. Parse settings definitions
        let setting_names: Vec<String> = pops_file
            .settings
            .iter()
            .filter_map(|map| map.keys().next().cloned())
            .collect();

        // 5. Parse quality tiers
        let tiers: Vec<Vec<String>> = pops_file
            .pops
            .iter()
            .map(|tier| {
                // Values are keyed by 1-based index as strings
                (1..=setting_names.len())
                    .map(|i| {
                        tier.values
                            .get(&i.to_string())
                            .cloned()
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .collect();

        // 6. Build resolution map
        let resolution_map: Vec<(String, usize)> = ops_entries
            .iter()
            .map(|e| (e.resolution.clone(), e.pops.saturating_sub(1))) // pops is 1-based, convert to 0-based
            .collect();

        // 7. Pick the best pops level for this display
        let (selected_pops, resolution_source, target_fps) =
            pick_pops_for_resolution(&ops_entries, display_res, tiers.len());

        Ok(NvOpsProfile {
            nvidia_game_id: game_id.to_string(),
            setting_names,
            tiers,
            resolution_map,
            selected_pops,
            nvidia_recommended_pops: selected_pops,
            resolution_source,
            target_fps,
        })
    }
}

// ─── Helpers ───

fn nvbackend_recommendations_dir() -> Option<PathBuf> {
    let local_app_data = std::env::var("LOCALAPPDATA").ok()?;
    let path = PathBuf::from(local_app_data)
        .join("NVIDIA Corporation")
        .join("NVIDIA App")
        .join("NvBackend")
        .join("Recommendations");
    if path.is_dir() {
        Some(path)
    } else {
        None
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("Cannot read {}", path.display()))?;
    serde_json::from_str(&contents)
        .with_context(|| format!("Cannot parse JSON from {}", path.display()))
}

/// Locate the ops entries and pops.pub.tsv path from a profile hash directory.
/// Handles both flat and nested structures (regular/ subfolder or not).
fn load_ops_and_pops_path(hash_dir: &Path) -> Result<(Vec<OpsEntry>, PathBuf)> {
    // Try <hash>/regular/metadata.json
    let regular_meta = hash_dir.join("regular").join("metadata.json");
    let parent_meta = hash_dir.join("metadata.json");

    // First try to get ops from the parent metadata.json (which has regular.ops)
    if parent_meta.exists() {
        if let Ok(meta) = read_json::<ProfileMetadata>(&parent_meta) {
            // Prefer regular_rtx if available (more detailed for RTX cards)
            if let Some(ref block) = meta.regular_rtx {
                if let Some(ref ops) = block.ops {
                    let pops_path = find_pops_tsv(hash_dir, "regular_rtx")?;
                    return Ok((ops.clone(), pops_path));
                }
            }
            if let Some(ref block) = meta.regular {
                if let Some(ref ops) = block.ops {
                    let pops_path = find_pops_tsv(hash_dir, "regular")?;
                    return Ok((ops.clone(), pops_path));
                }
            }
        }
    }

    // Fallback: try <hash>/regular/metadata.json with a nested metadata wrapper
    if regular_meta.exists() {
        // This file may wrap the ops inside {"metadata": {"regular": { ... }}}
        #[derive(Deserialize)]
        struct WrappedMeta {
            metadata: Option<ProfileMetadata>,
            regular: Option<RegularBlock>,
        }
        if let Ok(wrapped) = read_json::<WrappedMeta>(&regular_meta) {
            let block = wrapped
                .metadata
                .and_then(|m| m.regular)
                .or(wrapped.regular);
            if let Some(block) = block {
                if let Some(ops) = block.ops {
                    let pops_path = hash_dir.join("regular").join("pops.pub.tsv");
                    if pops_path.exists() {
                        return Ok((ops, pops_path));
                    }
                }
            }
        }
    }

    anyhow::bail!(
        "Could not find OPS data in {}",
        hash_dir.display()
    )
}

fn find_pops_tsv(hash_dir: &Path, variant: &str) -> Result<PathBuf> {
    let path = hash_dir.join(variant).join("pops.pub.tsv");
    if path.exists() {
        return Ok(path);
    }
    // Some games only have a single pops.pub.tsv at the hash root
    let root_path = hash_dir.join("pops.pub.tsv");
    if root_path.exists() {
        return Ok(root_path);
    }
    // Search recursively
    for entry in std::fs::read_dir(hash_dir)?.flatten() {
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            let candidate = entry.path().join("pops.pub.tsv");
            if candidate.exists() {
                return Ok(candidate);
            }
        }
    }
    anyhow::bail!("No pops.pub.tsv found under {}", hash_dir.display())
}

/// Pick the best pops level for a given display resolution.
/// Returns (0-based pops index, description of how it was chosen, target fps).
///
/// When the user's resolution isn't in NVIDIA's data (e.g. 7680x2160 super-ultrawide),
/// we interpolate the pops level between the two bracketing resolutions based on pixel
/// count. This gives much more accurate recommendations than just picking the closest.
fn pick_pops_for_resolution(
    ops: &[OpsEntry],
    display_res: (u32, u32),
    tier_count: usize,
) -> (usize, String, Option<u32>) {
    if ops.is_empty() || tier_count == 0 {
        return (tier_count.saturating_sub(1), "max (no OPS data)".into(), None);
    }

    let display_str = format!("{}x{}", display_res.0, display_res.1);
    let display_pixels = display_res.0 as u64 * display_res.1 as u64;

    // Exact match
    if let Some(entry) = ops.iter().find(|e| e.resolution == display_str) {
        let idx = entry.pops.saturating_sub(1).min(tier_count - 1);
        return (idx, format!("{} (exact match)", entry.resolution), entry.rate);
    }

    // No exact match — collect all entries with valid resolutions and sort by pixel count
    let mut parsed: Vec<(&OpsEntry, u64)> = ops
        .iter()
        .filter_map(|e| {
            parse_resolution(&e.resolution).map(|(w, h)| (e, w as u64 * h as u64))
        })
        .collect();
    parsed.sort_by_key(|(_, px)| *px);

    if parsed.is_empty() {
        return (tier_count.saturating_sub(1), "max (no resolution match)".into(), None);
    }

    // Find lower bracket (largest res ≤ user's) and upper bracket (smallest res ≥ user's)
    let lower = parsed.iter().rev().find(|(_, px)| *px <= display_pixels);
    let upper = parsed.iter().find(|(_, px)| *px >= display_pixels);

    match (lower, upper) {
        (Some((lo_entry, lo_px)), Some((hi_entry, hi_px))) if lo_px != hi_px => {
            // Interpolate pops between the two brackets
            let lo_pops = lo_entry.pops as f64;
            let hi_pops = hi_entry.pops as f64;
            let ratio = (display_pixels - lo_px) as f64 / (hi_px - lo_px) as f64;
            // Higher pixel count → lower pops (more demanding), so interpolate toward hi_pops
            let interp_pops = lo_pops + ratio * (hi_pops - lo_pops);
            let interp_pops = interp_pops.round() as usize;
            let idx = interp_pops.saturating_sub(1).min(tier_count - 1);
            let rate = hi_entry.rate.or(lo_entry.rate);
            (
                idx,
                format!(
                    "{} (interpolated between {} and {})",
                    display_str, lo_entry.resolution, hi_entry.resolution
                ),
                rate,
            )
        }
        // User's resolution is below all available entries
        (None, Some((entry, _))) => {
            let idx = entry.pops.saturating_sub(1).min(tier_count - 1);
            (idx, format!("{} (below {})", display_str, entry.resolution), entry.rate)
        }
        // User's resolution is above all available entries
        (Some((entry, _)), None) => {
            let idx = entry.pops.saturating_sub(1).min(tier_count - 1);
            (idx, format!("{} (above {})", display_str, entry.resolution), entry.rate)
        }
        // Only one entry, or lower == upper (shouldn't happen after exact match check)
        _ => {
            let (entry, _) = parsed.first().unwrap();
            let idx = entry.pops.saturating_sub(1).min(tier_count - 1);
            (idx, format!("{} (nearest {})", display_str, entry.resolution), entry.rate)
        }
    }
}

fn parse_resolution(s: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = s.split('x').collect();
    if parts.len() == 2 {
        let w: u32 = parts[0].parse().ok()?;
        let h: u32 = parts[1].parse().ok()?;
        Some((w, h))
    } else {
        None
    }
}

// ─── Resolution injection into NVIDIA metadata ───

/// Result of injecting a resolution into NVIDIA OPS metadata files.
#[derive(Debug, Default)]
pub struct InjectResult {
    pub patched: usize,
    pub skipped_existing: usize,
    pub errors: Vec<(String, String)>,
}

impl NvOpsIndex {
    /// Inject a custom resolution entry into every game's metadata.json so that
    /// the NVIDIA App can recognise it. The pops level is interpolated from the
    /// existing resolution→pops mapping.
    ///
    /// This modifies `<game>/<ce_hash>/metadata.json` in-place using
    /// `serde_json::Value` to preserve all unknown fields.
    pub fn inject_resolution(&self, resolution: (u32, u32)) -> InjectResult {
        let res_str = format!("{}x{}", resolution.0, resolution.1);
        let mut result = InjectResult::default();

        for (game_id, game_dir) in &self.games {
            match inject_resolution_for_game(game_dir, &res_str) {
                Ok(InjectionOutcome::Patched) => result.patched += 1,
                Ok(InjectionOutcome::AlreadyExists) => result.skipped_existing += 1,
                Ok(InjectionOutcome::NoOpsData) => {
                    result.errors.push((game_id.clone(), "no OPS data found".into()));
                }
                Err(e) => {
                    result.errors.push((game_id.clone(), e.to_string()));
                }
            }
        }

        result
    }
}

enum InjectionOutcome {
    Patched,
    AlreadyExists,
    NoOpsData,
}

fn inject_resolution_for_game(game_dir: &Path, res_str: &str) -> Result<InjectionOutcome> {
    // 1. Read profiles_metadata.json to find the current hash
    let profiles_meta_path = game_dir.join("profiles_metadata.json");
    let profiles_meta: ProfilesMetadata = read_json(&profiles_meta_path)?;
    let hash_dir = game_dir.join(&profiles_meta.ce);
    let meta_path = hash_dir.join("metadata.json");

    if !meta_path.exists() {
        return Ok(InjectionOutcome::NoOpsData);
    }

    // 2. Patch the top-level <hash>/metadata.json (has regular_rtx.ops at root)
    let (any_patched, found_ops) = patch_ops_in_file(&meta_path, res_str, &["regular_rtx", "regular"])?;

    // 3. Also patch subdirectory metadata files like <hash>/regular_rtx/metadata.json
    //    which nest ops under metadata.regular_rtx.ops
    for variant in ["regular_rtx", "regular"] {
        let sub_meta = hash_dir.join(variant).join("metadata.json");
        if sub_meta.exists() {
            // This file wraps ops inside {"metadata": {"<variant>": {"ops": [...]}}}
            let _ = patch_ops_in_file_nested(&sub_meta, res_str, variant);
        }
    }

    if !found_ops {
        return Ok(InjectionOutcome::NoOpsData);
    }
    if !any_patched {
        return Ok(InjectionOutcome::AlreadyExists);
    }
    Ok(InjectionOutcome::Patched)
}

/// Patch ops arrays at the root level: root.<variant>.ops
/// Returns `(patched, found_ops_array)`.
/// - `found_ops_array` = true if at least one ops array was present in the file
/// - `patched` = true if the resolution was newly injected
fn patch_ops_in_file(path: &Path, res_str: &str, variants: &[&str]) -> Result<(bool, bool)> {
    let contents = std::fs::read_to_string(path)?;
    let mut root: serde_json::Value = serde_json::from_str(&contents)?;
    let mut any_patched = false;
    let mut found_ops = false;

    for &variant in variants {
        if let Some(ops_array) = root
            .get_mut(variant)
            .and_then(|v| v.get_mut("ops"))
            .and_then(|v| v.as_array_mut())
        {
            found_ops = true;
            if inject_into_ops_array(ops_array, res_str)? {
                any_patched = true;
            }
        }
    }

    if any_patched {
        let output = serde_json::to_string(&root)?;
        std::fs::write(path, output)?;
    }
    Ok((any_patched, found_ops))
}

/// Patch ops array nested under metadata.<variant>.ops
fn patch_ops_in_file_nested(path: &Path, res_str: &str, variant: &str) -> Result<bool> {
    let contents = std::fs::read_to_string(path)?;
    let mut root: serde_json::Value = serde_json::from_str(&contents)?;
    let mut patched = false;

    if let Some(ops_array) = root
        .get_mut("metadata")
        .and_then(|v| v.get_mut(variant))
        .and_then(|v| v.get_mut("ops"))
        .and_then(|v| v.as_array_mut())
    {
        patched = inject_into_ops_array(ops_array, res_str)?;
    }

    if patched {
        let output = serde_json::to_string(&root)?;
        std::fs::write(path, output)?;
    }
    Ok(patched)
}

/// Inject a resolution entry into an ops array. Returns true if injected.
fn inject_into_ops_array(ops_array: &mut Vec<serde_json::Value>, res_str: &str) -> Result<bool> {
    // Check if resolution already present
    let already = ops_array.iter().any(|entry| {
        entry.get("resolution").and_then(|v| v.as_str()) == Some(res_str)
    });
    if already {
        return Ok(false);
    }

    // Parse existing entries for interpolation
    let entries: Vec<OpsEntry> = ops_array
        .iter()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect();

    if entries.is_empty() {
        return Ok(false);
    }

    // Calculate interpolated pops (1-based, matching NVIDIA's format)
    let interp = interpolate_pops_1based(&entries, res_str);

    // Pick the rate from the nearest entry
    let rate = entries.iter().find_map(|e| e.rate).unwrap_or(60);

    // Build the new entry
    let new_entry = serde_json::json!({
        "resolution": res_str,
        "pops": interp,
        "rate": rate,
        "belowMinSpec": false
    });

    // Insert at the beginning so it's found first
    ops_array.insert(0, new_entry);
    Ok(true)
}

/// Interpolate a 1-based pops level for a given resolution string from existing OPS entries.
fn interpolate_pops_1based(entries: &[OpsEntry], res_str: &str) -> usize {
    let target = match parse_resolution(res_str) {
        Some((w, h)) => w as u64 * h as u64,
        None => return entries.last().map(|e| e.pops).unwrap_or(1),
    };

    // Sort by pixel count
    let mut parsed: Vec<(&OpsEntry, u64)> = entries
        .iter()
        .filter_map(|e| parse_resolution(&e.resolution).map(|(w, h)| (e, w as u64 * h as u64)))
        .collect();
    parsed.sort_by_key(|(_, px)| *px);

    if parsed.is_empty() {
        return entries.last().map(|e| e.pops).unwrap_or(1);
    }

    let lower = parsed.iter().rev().find(|(_, px)| *px <= target);
    let upper = parsed.iter().find(|(_, px)| *px >= target);

    match (lower, upper) {
        (Some((lo, lo_px)), Some((hi, hi_px))) if lo_px != hi_px => {
            let ratio = (target - lo_px) as f64 / (hi_px - lo_px) as f64;
            let interp = lo.pops as f64 + ratio * (hi.pops as f64 - lo.pops as f64);
            (interp.round() as usize).max(1)
        }
        (None, Some((entry, _))) => entry.pops,
        (Some((entry, _)), None) => entry.pops,
        _ => parsed.first().map(|(e, _)| e.pops).unwrap_or(1),
    }
}

/// Convert a human-readable game name to NVIDIA's snake_case identifier.
/// E.g. "Divinity: Original Sin 2 - Definitive Edition"
///    → "divinity_original_sin_2_definitive_edition"
fn normalize_game_name(name: &str) -> String {
    name.to_lowercase()
        .replace('\'', "")         // Baldur's → Baldurs (not Baldur_s)
        .replace('\u{2019}', "")   // right single quote
        .replace('&', " and ")      // Mount & Blade → Mount and Blade
        .replace(|c: char| !c.is_alphanumeric() && c != ' ', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
}
