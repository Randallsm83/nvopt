//! DRS (Driver) settings: NVAPI IDs and helpers to build concrete profiles

use crate::models::{DrsProfile, DrsSetting, GameCapabilities, HardwareProfile, NvOpsProfile};

// NVAPI Setting IDs (from NvApiDriverSettings.h)
#[allow(dead_code)]
pub mod id {
    pub const VSYNCMODE_ID: u32 = 0x00A879CF;
    pub const VSYNCVRRCONTROL_ID: u32 = 0x10A879CE; // Variable Refresh Rate (G-SYNC/FreeSync)
    pub const PREFERRED_PSTATE_ID: u32 = 0x1057EB71; // Power management mode
    pub const QUALITY_ENHANCEMENTS_ID: u32 = 0x00CE2691; // Texture filtering - Quality
    pub const OGL_TRIPLE_BUFFER_ID: u32 = 0x20FDD1F9; // Triple buffering
    pub const OGL_THREAD_CONTROL_ID: u32 = 0x20C1221E; // Threaded optimization (OpenGL)
    pub const OGL_CPL_GDI_COMPATIBILITY_ID: u32 = 0x2072C5A3; // OpenGL GDI compatibility
    pub const OGL_CPL_PREFER_DXPRESENT_ID: u32 = 0x20D690F8; // Vulkan/OpenGL present method
    pub const PS_SHADERDISKCACHE_ID: u32 = 0x00198FFF; // Shader cache
    pub const LOW_LATENCY_MODE_ID: u32 = 0x10835000; // Low Latency Mode (Reflex driver-side)
    pub const ANISO_MODE_ID: u32 = 0x00E73211; // Anisotropic filtering mode
    pub const ANISO_LEVEL_ID: u32 = 0x101E61A9; // Anisotropic filtering level
    pub const FRL_FPS_ID: u32 = 0x10834FEE; // Frame Rate Limiter v3 (FPS target)
    pub const PRERENDER_LIMIT_ID: u32 = 0x007BA09E; // Max pre-rendered frames
    pub const THREADED_OPT_ID: u32 = 0x20C1221E; // Threaded optimization
    pub const PREFERRED_REFRESH_RATE_ID: u32 = 0x0064B541; // Preferred refresh rate
}

// Selected enum values
#[allow(dead_code)]
pub mod val {
    // VSYNC
    pub const VSYNCMODE_PASSIVE: u32 = 0x6092_5292; // App-controlled
    pub const VSYNCMODE_FORCEOFF: u32 = 0x0841_6747;
    pub const VSYNCMODE_FORCEON: u32 = 0x4781_4940;

    // VRR (G-SYNC/FreeSync Compatible)
    pub const VSYNCVRR_DISABLE: u32 = 0x0000_0000;
    pub const VSYNCVRR_ENABLE: u32 = 0x0000_0001;

    // Power management
    pub const PSTATE_ADAPTIVE: u32 = 0x0000_0000;
    pub const PSTATE_PREFER_MAX: u32 = 0x0000_0001;
    pub const PSTATE_OPTIMAL_POWER: u32 = 0x0000_0005;

    // Quality Enhancements (Texture filtering quality)
    pub const QUAL_HIGH_QUALITY: u32 = 0xFFFF_FFF6; // High Quality
    pub const QUAL_QUALITY: u32 = 0x0000_0000;      // Quality (default)
    pub const QUAL_PERFORMANCE: u32 = 0x0000_000A;  // Performance
    pub const QUAL_HIGH_PERF: u32 = 0x0000_0014;    // High Performance

    // OpenGL-only toggles
    pub const OGL_TRIPLE_BUFFER_DISABLED: u32 = 0x0;
    pub const OGL_TRIPLE_BUFFER_ENABLED: u32 = 0x1;

    pub const OGL_THREAD_ENABLE: u32 = 0x1;
    pub const OGL_THREAD_DISABLE: u32 = 0x2;

    // OpenGL GDI compatibility
    pub const OGL_GDI_PREFER_DISABLED: u32 = 0x0;
    pub const OGL_GDI_PREFER_ENABLED: u32 = 0x1;
    pub const OGL_GDI_AUTO: u32 = 0x2;

    // Vulkan/OpenGL present method
    pub const OGL_DXPRESENT_PREFER_DISABLED: u32 = 0x0;
    pub const OGL_DXPRESENT_PREFER_ENABLED: u32 = 0x1;
    pub const OGL_DXPRESENT_AUTO: u32 = 0x2;

    // Shader Cache
    pub const SHADER_CACHE_OFF: u32 = 0x0;
    pub const SHADER_CACHE_ON: u32 = 0x1;

    // Low Latency Mode
    pub const LOW_LATENCY_OFF: u32 = 0x0;
    pub const LOW_LATENCY_ON: u32 = 0x1;
    pub const LOW_LATENCY_ULTRA: u32 = 0x2;

    // Anisotropic filtering mode
    pub const ANISO_MODE_APP: u32 = 0x0;
    pub const ANISO_MODE_ON: u32 = 0x1;

    // Threaded optimization
    pub const THREADED_OPT_AUTO: u32 = 0x0;
    pub const THREADED_OPT_ON: u32 = 0x1;

    // Preferred refresh rate
    pub const PREFERRED_REFRESH_APP: u32 = 0x0;
    pub const PREFERRED_REFRESH_HIGHEST: u32 = 0x1;
}

pub fn build_default_profile(
    hw: &HardwareProfile,
    caps: &GameCapabilities,
    nvops: Option<&NvOpsProfile>,
) -> DrsProfile {
    let mut settings: Vec<DrsSetting> = Vec::new();
    let has_dlss = caps.supports_dlss.unwrap_or(false);
    let has_frame_gen = caps.supports_frame_gen.unwrap_or(false);
    let has_rt = caps.supports_ray_tracing.unwrap_or(false);

    // ── Latency & sync ──

    // Low Latency Mode: Ultra when game has Reflex/Frame Gen, On otherwise
    let (ll_val, ll_label) = if has_frame_gen || has_dlss {
        (val::LOW_LATENCY_ULTRA, "Ultra")
    } else {
        (val::LOW_LATENCY_ON, "On")
    };
    settings.push(DrsSetting {
        id: id::LOW_LATENCY_MODE_ID,
        name: "Low Latency Mode".into(),
        value: ll_val,
        value_name: Some(ll_label.into()),
    });

    // VRR / G-SYNC
    settings.push(DrsSetting {
        id: id::VSYNCVRRCONTROL_ID,
        name: "Variable Refresh Rate (VRR/G-SYNC)".into(),
        value: val::VSYNCVRR_ENABLE,
        value_name: Some("Enable".into()),
    });

    // V-Sync: app-controlled (let G-SYNC handle tearing)
    settings.push(DrsSetting {
        id: id::VSYNCMODE_ID,
        name: "Vertical Sync".into(),
        value: val::VSYNCMODE_PASSIVE,
        value_name: Some("Use the 3D application setting".into()),
    });

    // Preferred refresh rate: highest available
    settings.push(DrsSetting {
        id: id::PREFERRED_REFRESH_RATE_ID,
        name: "Preferred refresh rate".into(),
        value: val::PREFERRED_REFRESH_HIGHEST,
        value_name: Some("Highest available".into()),
    });

    // Frame rate limiter: refresh - 3 for G-SYNC sweet spot
    if hw.display_refresh_hz >= 120 {
        let cap = hw.display_refresh_hz.saturating_sub(3);
        settings.push(DrsSetting {
            id: id::FRL_FPS_ID,
            name: "Max Frame Rate".into(),
            value: cap,
            value_name: Some(format!("{cap} FPS (refresh-3 for G-SYNC)")),
        });
    }

    // Max pre-rendered frames: 1 for lowest input lag
    settings.push(DrsSetting {
        id: id::PRERENDER_LIMIT_ID,
        name: "Max pre-rendered frames".into(),
        value: 1,
        value_name: Some("1".into()),
    });

    // ── Performance ──

    // Power management: max performance
    settings.push(DrsSetting {
        id: id::PREFERRED_PSTATE_ID,
        name: "Power management mode".into(),
        value: val::PSTATE_PREFER_MAX,
        value_name: Some("Prefer maximum performance".into()),
    });

    // Threaded optimization: On
    settings.push(DrsSetting {
        id: id::THREADED_OPT_ID,
        name: "Threaded optimization".into(),
        value: val::THREADED_OPT_ON,
        value_name: Some("On".into()),
    });

    // Shader Cache: On
    settings.push(DrsSetting {
        id: id::PS_SHADERDISKCACHE_ID,
        name: "Shader Cache".into(),
        value: val::SHADER_CACHE_ON,
        value_name: Some("On".into()),
    });

    // ── Filtering ──

    // Texture filtering quality
    let qual = match hw.gpu_tier {
        crate::models::GpuTier::Ultra => val::QUAL_HIGH_QUALITY,
        crate::models::GpuTier::High => val::QUAL_QUALITY,
        crate::models::GpuTier::Mid => val::QUAL_QUALITY,
        _ => val::QUAL_PERFORMANCE,
    };
    let qual_label = match qual {
        val::QUAL_HIGH_QUALITY => "High quality",
        val::QUAL_QUALITY => "Quality",
        val::QUAL_PERFORMANCE => "Performance",
        _ => "High performance",
    };
    settings.push(DrsSetting {
        id: id::QUALITY_ENHANCEMENTS_ID,
        name: "Texture filtering - Quality".into(),
        value: qual,
        value_name: Some(qual_label.into()),
    });

    // Anisotropic filtering: Only override if OPS doesn't already set it to 16x.
    let ops_sets_af_16x = nvops
        .map(|p| {
            p.recommended_settings()
                .iter()
                .any(|s| {
                    let n = s.name.to_lowercase();
                    let v = s.value.to_lowercase();
                    (n.contains("texture filtering") || n.contains("anisotropic"))
                        && v.contains("16")
                })
        })
        .unwrap_or(false);

    if matches!(hw.gpu_tier, crate::models::GpuTier::Ultra | crate::models::GpuTier::High)
        && !ops_sets_af_16x
    {
        settings.push(DrsSetting {
            id: id::ANISO_MODE_ID,
            name: "Anisotropic filtering mode".into(),
            value: val::ANISO_MODE_ON,
            value_name: Some("Override application setting".into()),
        });
        settings.push(DrsSetting {
            id: id::ANISO_LEVEL_ID,
            name: "Anisotropic filtering level".into(),
            value: 16,
            value_name: Some("16x".into()),
        });
    }

    // Only include OpenGL/Vulkan settings when the game actually uses those APIs
    let api = caps.graphics_api.as_deref().unwrap_or("").to_lowercase();
    let uses_opengl = api.contains("opengl");
    let uses_vulkan = api.contains("vulkan");

    if uses_opengl || uses_vulkan {
        // 6) Vulkan/OpenGL present method: Auto
        settings.push(DrsSetting {
            id: id::OGL_CPL_PREFER_DXPRESENT_ID,
            name: "Vulkan/OpenGL present method".into(),
            value: val::OGL_DXPRESENT_AUTO,
            value_name: Some("Auto".into()),
        });
    }

    if uses_opengl {
        // 7) OpenGL GDI compatibility: Auto
        settings.push(DrsSetting {
            id: id::OGL_CPL_GDI_COMPATIBILITY_ID,
            name: "OpenGL GDI compatibility".into(),
            value: val::OGL_GDI_AUTO,
            value_name: Some("Auto".into()),
        });

        // 8) Threaded optimization (OpenGL): Enable
        settings.push(DrsSetting {
            id: id::OGL_THREAD_CONTROL_ID,
            name: "OpenGL threaded optimization".into(),
            value: val::OGL_THREAD_ENABLE,
            value_name: Some("On".into()),
        });

        // 9) Triple buffering (OpenGL): Off
        settings.push(DrsSetting {
            id: id::OGL_TRIPLE_BUFFER_ID,
            name: "OpenGL triple buffering".into(),
            value: val::OGL_TRIPLE_BUFFER_DISABLED,
            value_name: Some("Off".into()),
        });
    }

    let mut notes: Vec<String> = Vec::new();

    if has_frame_gen {
        notes.push("Enable NVIDIA Reflex (On + Boost) in-game when using Frame Generation.".into());
    }
    if has_rt && matches!(hw.gpu_tier, crate::models::GpuTier::Ultra | crate::models::GpuTier::High) {
        notes.push("Ray Tracing supported — enable in-game for best visuals.".into());
    }
    if has_dlss {
        notes.push("DLSS supported — use Quality or Balanced mode for best image/perf ratio.".into());
    }

    DrsProfile { settings, notes }
}