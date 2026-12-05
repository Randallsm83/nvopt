use anyhow::{Context, Result};
use std::process::Command;

use crate::models::{GpuTier, HardwareProfile};

pub fn detect_hardware() -> Result<HardwareProfile> {
    // GPU is critical — if we can't detect it, bail
    let (gpu_name, gpu_vram_mb, driver_version) = detect_gpu()?;
    // Display is critical for resolution-based recommendations
    let (res, refresh) = detect_display()?;
    // CPU and RAM are nice-to-have; don't let them kill detection
    let cpu_name = detect_cpu().unwrap_or_else(|_| "Unknown CPU".to_string());
    let ram_total_mb = detect_ram().unwrap_or(0);
    let gpu_tier = GpuTier::from_gpu_name(&gpu_name, gpu_vram_mb);

    Ok(HardwareProfile {
        gpu_name,
        gpu_vram_mb,
        driver_version,
        cpu_name,
        ram_total_mb,
        display_resolution: res,
        display_refresh_hz: refresh,
        gpu_tier,
    })
}

fn detect_gpu() -> Result<(String, u32, String)> {
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,memory.total,driver_version",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .context("Failed to run nvidia-smi. Is an NVIDIA GPU installed?")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = stdout.trim().splitn(3, ", ").collect();

    if parts.len() < 3 {
        anyhow::bail!("Unexpected nvidia-smi output: {stdout}");
    }

    let name = parts[0].trim().to_string();
    let vram: u32 = parts[1].trim().parse().unwrap_or(0);
    let driver = parts[2].trim().to_string();

    Ok((name, vram, driver))
}

fn detect_cpu() -> Result<String> {
    // Try Get-CimInstance first (modern), fall back to wmic (deprecated)
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_Processor | Select-Object -First 1).Name",
        ])
        .output();

    if let Ok(out) = output {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return Ok(name);
        }
    }

    // Fallback: wmic (may not exist on newer Windows)
    if let Ok(out) = Command::new("wmic")
        .args(["cpu", "get", "name", "/value"])
        .output()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            let line = line.trim();
            if let Some(val) = line.strip_prefix("Name=") {
                let val = val.trim();
                if !val.is_empty() {
                    return Ok(val.to_string());
                }
            }
        }
    }

    Ok("Unknown CPU".to_string())
}

fn detect_ram() -> Result<u64> {
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_OperatingSystem).TotalVisibleMemorySize",
        ])
        .output()
        .context("Failed to query RAM")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let kb: u64 = stdout.trim().parse().unwrap_or(0);
    Ok(kb / 1024) // convert to MB
}

fn detect_display() -> Result<((u32, u32), u32)> {
    // Use Win32_VideoController for native (physical) resolution — not DPI-scaled.
    // PrimaryScreen.Bounds returns DPI-scaled values (e.g. 6144x1728 for a
    // 7680x2160 display at 125% scaling), which is wrong for OPS lookups.
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            r#"$vc = Get-CimInstance Win32_VideoController | Where-Object { $_.Name -match 'NVIDIA' } | Select-Object -First 1; "$($vc.CurrentHorizontalResolution)x$($vc.CurrentVerticalResolution)x$($vc.CurrentRefreshRate)""#,
        ])
        .output();

    if let Ok(out) = output {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let parts: Vec<&str> = stdout.trim().split('x').collect();
        if parts.len() == 3 {
            let w: u32 = parts[0].parse().unwrap_or(0);
            let h: u32 = parts[1].parse().unwrap_or(0);
            let r: u32 = parts[2].parse().unwrap_or(60);
            if w > 0 && h > 0 {
                return Ok(((w, h), r));
            }
        }
    }

    // Fallback: PrimaryScreen.Bounds (DPI-scaled, but better than nothing)
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            r#"
            Add-Type -AssemblyName System.Windows.Forms
            $screen = [System.Windows.Forms.Screen]::PrimaryScreen
            $bounds = $screen.Bounds
            Write-Output "$($bounds.Width)x$($bounds.Height)"
            "#,
        ])
        .output();

    let (width, height) = if let Ok(out) = output {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let parts: Vec<&str> = stdout.trim().split('x').collect();
        if parts.len() == 2 {
            let w: u32 = parts[0].parse().unwrap_or(2560);
            let h: u32 = parts[1].parse().unwrap_or(1440);
            (w, h)
        } else {
            (2560, 1440)
        }
    } else {
        (2560, 1440)
    };

    Ok(((width, height), 60))
}

impl std::fmt::Display for HardwareProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} ({}MB) │ {} │ {}MB RAM │ {}x{}@{}Hz │ Tier: {}",
            self.gpu_name,
            self.gpu_vram_mb,
            self.cpu_name,
            self.ram_total_mb,
            self.display_resolution.0,
            self.display_resolution.1,
            self.display_refresh_hz,
            self.gpu_tier.label(),
        )
    }
}
