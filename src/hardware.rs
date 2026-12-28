#![allow(dead_code)]
//! Hardware topology discovery, Intel E-core / AMD X3D CCD thread affinity,
//! multi-GPU (iGPU + dGPU) classification, and live active-game detection.
//!
//! Ensures YouTube playback runs with **minimal resource impact** and **zero FPS drops
//! while gaming** by:
//! 1. Pinning background/UI/audio/network threads to **Intel Efficiency (E) cores**
//!    or **AMD non-3D-V-Cache frequency CCDs** (keeping P-cores and X3D V-Cache 100% free for games).
//! 2. Detecting active fullscreen/borderless 3D games and automatically offloading video
//!    decoding & scaling to the **iGPU** (Intel QuickSync / AMD VCN iGPU) whenever present,
//!    or using fixed-function NVDEC/VCN media silicon without heavy shaders on dGPU-only PCs.

use crate::model::{DecodeMode, HdrMode, UpscaleMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuTopologyKind {
    IntelHybrid { p_cores: usize, e_cores: usize },
    AmdX3dDualCcd { x3d_l3_mb: usize, freq_ccd_cores: usize },
    AmdX3dSingleCcd { l3_mb: usize },
    Standard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

impl GpuVendor {
    pub fn label(self) -> &'static str {
        match self {
            GpuVendor::Nvidia => "NVIDIA",
            GpuVendor::Amd => "AMD",
            GpuVendor::Intel => "Intel",
            GpuVendor::Other => "GPU",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GpuAdapterInfo {
    pub adapter_index: u32,
    pub name: String,
    pub vendor: GpuVendor,
    pub dedicated_vram_mb: u64,
    pub is_igpu: bool,
    pub supports_nvidia_vsr: bool,
    pub supports_nvidia_rtx_hdr: bool,
    pub supports_intel_vsr: bool,
    pub supports_av1_hw: bool,
}

#[derive(Debug, Clone)]
pub struct HardwareProfile {
    pub logical_cpus: usize,
    pub cpu_topology: CpuTopologyKind,
    /// Bitmask of efficiency cores (Intel E-cores or AMD non-X3D CCD) for low-impact pinning.
    pub efficiency_core_mask: Option<usize>,
    pub gpus: Vec<GpuAdapterInfo>,
    pub igpu_index: Option<usize>,
    pub dgpu_index: Option<usize>,
    pub nvidia_rtx_index: Option<usize>,
}

/// Runtime decode & upscaling plan chosen for the current hardware + gaming state.
#[derive(Debug, Clone)]
pub struct ActiveDecodePlan {
    pub adapter_index: Option<u32>,
    pub adapter_name: String,
    pub adapter_vendor: GpuVendor,
    pub use_cpu_only: bool,
    pub effective_upscale: UpscaleMode,
    pub effective_hdr: HdrMode,
    pub gaming_detected: bool,
    pub av1_hw_supported: bool,
    pub reason: String,
}

impl HardwareProfile {
    pub fn detect() -> Self {
        let logical_cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);

        #[cfg(windows)]
        let (cpu_topology, efficiency_core_mask) = detect_windows_cpu_topology();
        #[cfg(not(windows))]
        let (cpu_topology, efficiency_core_mask) = (CpuTopologyKind::Standard, None);

        #[cfg(windows)]
        let gpus = detect_windows_dxgi_gpus();
        #[cfg(not(windows))]
        let gpus: Vec<GpuAdapterInfo> = Vec::new();

        let igpu_index = gpus.iter().position(|g| g.is_igpu);
        let dgpu_index = gpus
            .iter()
            .enumerate()
            .filter(|(_, g)| !g.is_igpu)
            .max_by_key(|(_, g)| g.dedicated_vram_mb)
            .map(|(i, _)| i);
        let nvidia_rtx_index = gpus.iter().position(|g| g.supports_nvidia_vsr);

        Self {
            logical_cpus,
            cpu_topology,
            efficiency_core_mask,
            gpus,
            igpu_index,
            dgpu_index,
            nvidia_rtx_index,
        }
    }

    pub fn summary_line(&self) -> String {
        let cpu_desc = match self.cpu_topology {
            CpuTopologyKind::IntelHybrid { p_cores, e_cores } => {
                format!("Intel Hybrid ({p_cores}P + {e_cores}E cores, E-core pinning active)")
            }
            CpuTopologyKind::AmdX3dDualCcd {
                x3d_l3_mb,
                freq_ccd_cores,
            } => format!(
                "AMD X3D Dual-CCD ({x3d_l3_mb}MB V-Cache CCD protected; {freq_ccd_cores} freq-CCD threads)"
            ),
            CpuTopologyKind::AmdX3dSingleCcd { l3_mb } => {
                format!("AMD X3D ({l3_mb}MB 3D V-Cache, EcoQoS active)")
            }
            CpuTopologyKind::Standard => format!("{} logical CPUs", self.logical_cpus),
        };
        let gpu_desc = if self.gpus.is_empty() {
            "CPU-only".to_string()
        } else {
            self.gpus
                .iter()
                .map(|g| {
                    format!(
                        "{} ({}, {}MB{})",
                        g.name,
                        if g.is_igpu { "iGPU" } else { "dGPU" },
                        g.dedicated_vram_mb,
                        if g.supports_nvidia_vsr { ", RTX VSR/HDR" } else { "" }
                    )
                })
                .collect::<Vec<_>>()
                .join(" + ")
        };
        format!("{cpu_desc} | {gpu_desc}")
    }

    pub fn has_nvidia_vsr(&self) -> bool {
        self.nvidia_rtx_index.is_some()
    }

    pub fn has_intel_vsr(&self) -> bool {
        self.gpus.iter().any(|g| g.supports_intel_vsr)
    }

    pub fn any_av1_hw(&self) -> bool {
        self.gpus.iter().any(|g| g.supports_av1_hw)
    }

    /// Select the optimal GPU/CPU decode device, upscaling filter, and HDR pipeline
    /// given the user's preferences and whether a 3D game is currently running!
    pub fn select_decode_plan(
        &self,
        mode: DecodeMode,
        requested_upscale: UpscaleMode,
        requested_hdr: HdrMode,
        gaming_auto_optimize: bool,
        is_gaming: bool,
    ) -> ActiveDecodePlan {
        let gaming_active = gaming_auto_optimize && is_gaming;

        // 1. Choose target GPU adapter (or CPU Efficiency mode)
        let chosen_gpu: Option<&GpuAdapterInfo> = match mode {
            DecodeMode::CpuEfficiency => None,
            DecodeMode::PreferIgpu => self
                .igpu_index
                .or(self.dgpu_index)
                .and_then(|i| self.gpus.get(i)),
            DecodeMode::PreferDgpu => self
                .dgpu_index
                .or(self.igpu_index)
                .and_then(|i| self.gpus.get(i)),
            DecodeMode::AutoGamingAware => {
                if gaming_active {
                    // WHILE GAMING: strongly prefer iGPU (Intel QuickSync / AMD VCN iGPU)
                    // so the gaming dGPU keeps 100% of its shaders & memory bandwidth!
                    self.igpu_index
                        .or(self.dgpu_index)
                        .and_then(|i| self.gpus.get(i))
                } else {
                    // NOT GAMING: if NVIDIA VSR or RTX Video HDR is requested/Auto, pick RTX GPU!
                    let wants_rtx = matches!(
                        requested_upscale,
                        UpscaleMode::NvidiaVsr | UpscaleMode::Auto
                    ) || matches!(requested_hdr, HdrMode::NvidiaRtxHdr | HdrMode::Auto);
                    if wants_rtx {
                        self.nvidia_rtx_index
                            .or(self.dgpu_index)
                            .or(self.igpu_index)
                            .and_then(|i| self.gpus.get(i))
                    } else {
                        // Power-efficient default: iGPU if available, else dGPU
                        self.igpu_index
                            .or(self.dgpu_index)
                            .and_then(|i| self.gpus.get(i))
                    }
                }
            }
        };

        let Some(gpu) = chosen_gpu else {
            return ActiveDecodePlan {
                adapter_index: None,
                adapter_name: "CPU Efficiency Cores".to_string(),
                adapter_vendor: GpuVendor::Other,
                use_cpu_only: true,
                effective_upscale: UpscaleMode::Off,
                effective_hdr: if requested_hdr == HdrMode::Off {
                    HdrMode::Off
                } else {
                    HdrMode::Hdr10ToneMap
                },
                gaming_detected: gaming_active,
                av1_hw_supported: false,
                reason: "CPU efficiency-core software mode (0 MB VRAM)".to_string(),
            };
        };

        // 2. Choose effective upscaler compatible with the selected GPU + gaming state
        let effective_upscale = match requested_upscale {
            UpscaleMode::Off => UpscaleMode::Off,
            UpscaleMode::NvidiaVsr => {
                if gpu.supports_nvidia_vsr {
                    UpscaleMode::NvidiaVsr
                } else if gpu.supports_intel_vsr {
                    UpscaleMode::IntelVsr
                } else {
                    UpscaleMode::FidelityFxCas
                }
            }
            UpscaleMode::IntelVsr => {
                if gpu.supports_intel_vsr {
                    UpscaleMode::IntelVsr
                } else {
                    UpscaleMode::FidelityFxCas
                }
            }
            UpscaleMode::FidelityFxCas => {
                // On dGPU-only gaming PCs, skip extra compute shader during active games to protect 3D FPS
                if gaming_active && !gpu.is_igpu {
                    UpscaleMode::Off
                } else {
                    UpscaleMode::FidelityFxCas
                }
            }
            UpscaleMode::SharpLanczos => {
                if gaming_active && !gpu.is_igpu {
                    UpscaleMode::Off
                } else {
                    UpscaleMode::SharpLanczos
                }
            }
            UpscaleMode::Auto => {
                if gaming_active && !gpu.is_igpu {
                    // dGPU is running the game: keep fixed-function hardware decode only (zero shader contention!)
                    UpscaleMode::Off
                } else if gpu.supports_nvidia_vsr {
                    UpscaleMode::NvidiaVsr
                } else if gpu.supports_intel_vsr {
                    UpscaleMode::IntelVsr
                } else {
                    UpscaleMode::FidelityFxCas
                }
            }
        };

        // 3. Choose effective HDR mode (keep Auto so SDR streams stay true-color and HDR10 streams use RTX HDR / ACES!)
        let effective_hdr = match requested_hdr {
            HdrMode::Off => HdrMode::Off,
            HdrMode::NvidiaRtxHdr => {
                if gpu.supports_nvidia_rtx_hdr && !(gaming_active && !gpu.is_igpu) {
                    HdrMode::NvidiaRtxHdr
                } else {
                    HdrMode::Hdr10ToneMap
                }
            }
            HdrMode::Hdr10ToneMap => HdrMode::Hdr10ToneMap,
            HdrMode::Auto => {
                if gaming_active && !gpu.is_igpu {
                    HdrMode::Hdr10ToneMap
                } else {
                    HdrMode::Auto
                }
            }
        };

        let reason = if gaming_active {
            if gpu.is_igpu {
                format!(
                    "Game active -> offloaded to iGPU ({}) so gaming dGPU keeps 100% FPS",
                    gpu.name
                )
            } else {
                format!(
                    "Game active -> fixed-function hardware decode on {} (heavy shaders paused)",
                    gpu.name
                )
            }
        } else {
            format!(
                "{} ({}, {}, {})",
                gpu.name,
                if gpu.is_igpu { "iGPU" } else { "dGPU" },
                effective_upscale.label(),
                effective_hdr.label()
            )
        };

        ActiveDecodePlan {
            adapter_index: Some(gpu.adapter_index),
            adapter_name: gpu.name.clone(),
            adapter_vendor: gpu.vendor,
            use_cpu_only: false,
            effective_upscale,
            effective_hdr,
            gaming_detected: gaming_active,
            av1_hw_supported: gpu.supports_av1_hw,
            reason,
        }
    }
}

/// Pin the current background/UI/audio/network thread to **Intel E-cores** or **AMD non-X3D CCD**
/// and enable Windows EcoQoS power throttling so games keep 100% of P-cores and 3D V-Cache!
pub fn pin_current_thread_to_efficiency(hw: &HardwareProfile) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadAffinityMask, SetThreadInformation, SetThreadPriority,
            ThreadPowerThrottling, THREAD_POWER_THROTTLING_CURRENT_VERSION,
            THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
            THREAD_PRIORITY_BELOW_NORMAL,
        };
        let thread = GetCurrentThread();
        if let Some(mask) = hw.efficiency_core_mask {
            if mask != 0 {
                SetThreadAffinityMask(thread, mask);
            }
        }
        // Enable EcoQoS on Intel Hybrid / AMD X3D so Windows scheduler prefers E-cores / frequency CCD
        if !matches!(hw.cpu_topology, CpuTopologyKind::Standard) {
            let state = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            };
            let _ = SetThreadInformation(
                thread,
                ThreadPowerThrottling,
                &state as *const _ as *const _,
                std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
            );
            SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hw;
    }
}

/// Lightweight live active-game detector (takes <0.1 ms; safe to call every ~2 seconds).
/// Detects Direct3D/Vulkan fullscreen games (`SHQueryUserNotificationState`) AND borderless
/// fullscreen games covering a monitor (excluding our own process, Explorer, and web browsers).
pub fn detect_active_game() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Shell::{
            SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
        };
        use windows_sys::Win32::Foundation::{CloseHandle, RECT};
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        };
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW,
            PROCESS_QUERY_LIMITED_INFORMATION,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
        };

        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, &mut fg_pid);
        if fg_pid == 0 || fg_pid == GetCurrentProcessId() {
            return false;
        }

        // 1. Direct3D exclusive fullscreen game signal from Windows Shell
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN {
                return true;
            }
            // Borderless fullscreen check (verify it isn't desktop/browser/IDE)
            let is_busy = state == QUNS_BUSY;
            let mut wr = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut covers_monitor = false;
            if GetWindowRect(fg, &mut wr) != 0 {
                let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
                if !hmon.is_null() {
                    let mut mi: MONITORINFO = std::mem::zeroed();
                    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(hmon, &mut mi) != 0 {
                        let m = mi.rcMonitor;
                        covers_monitor = wr.left <= m.left + 2
                            && wr.top <= m.top + 2
                            && wr.right >= m.right - 2
                            && wr.bottom >= m.bottom - 2;
                    }
                }
            }

            if is_busy || covers_monitor {
                let proc_h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, fg_pid);
                if !proc_h.is_null() {
                    let mut buf = [0u16; 260];
                    let mut len = buf.len() as u32;
                    let ok = QueryFullProcessImageNameW(proc_h, 0, buf.as_mut_ptr(), &mut len);
                    CloseHandle(proc_h);
                    if ok != 0 && len > 0 {
                        let exe = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
                        let fname = exe.rsplit('\\').next().unwrap_or("");
                        let non_game = matches!(
                            fname,
                            "explorer.exe"
                                | "shellexperiencehost.exe"
                                | "searchhost.exe"
                                | "chrome.exe"
                                | "msedge.exe"
                                | "firefox.exe"
                                | "brave.exe"
                                | "opera.exe"
                                | "code.exe"
                                | "discord.exe"
                                | "vlc.exe"
                                | "mpv.exe"
                                | "yt-rust.exe"
                                | "ytm-rust.exe"
                                | "windowsterminal.exe"
                                | "powershell.exe"
                                | "cmd.exe"
                                | "taskmgr.exe"
                                | "lockapp.exe"
                        );
                        if !non_game {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
fn detect_windows_cpu_topology() -> (CpuTopologyKind, Option<usize>) {
    use windows_sys::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, RelationCache, RelationProcessorCore,
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
    };

    let mut efficiency_levels: Vec<(u8, usize)> = Vec::new(); // (efficiency_class, bitmask)
    let mut l3_ccds: Vec<(u32, usize)> = Vec::new(); // (l3_bytes, bitmask)

    unsafe {
        // 1. Inspect processor cores (`EfficiencyClass` identifies Intel P-cores vs E-cores!)
        let mut len = 0u32;
        GetLogicalProcessorInformationEx(RelationProcessorCore, std::ptr::null_mut(), &mut len);
        if len > 0 {
            let mut buf = vec![0u8; len as usize];
            if GetLogicalProcessorInformationEx(
                RelationProcessorCore,
                buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
                &mut len,
            ) != 0
            {
                let mut offset = 0usize;
                while offset + std::mem::size_of::<u32>() * 2 <= len as usize {
                    let info = &*(buf.as_ptr().add(offset)
                        as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
                    if info.Size == 0 {
                        break;
                    }
                    let eff = info.Anonymous.Processor.EfficiencyClass;
                    let mask = info.Anonymous.Processor.GroupMask[0].Mask;
                    efficiency_levels.push((eff, mask));
                    offset += info.Size as usize;
                }
            }
        }

        // 2. Inspect L3 caches (`RelationCache` identifies AMD X3D 96MB V-Cache CCD vs 32MB freq CCD!)
        let mut clen = 0u32;
        GetLogicalProcessorInformationEx(RelationCache, std::ptr::null_mut(), &mut clen);
        if clen > 0 {
            let mut buf = vec![0u8; clen as usize];
            if GetLogicalProcessorInformationEx(
                RelationCache,
                buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
                &mut clen,
            ) != 0
            {
                let mut offset = 0usize;
                while offset + std::mem::size_of::<u32>() * 2 <= clen as usize {
                    let info = &*(buf.as_ptr().add(offset)
                        as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
                    if info.Size == 0 {
                        break;
                    }
                    let cache = info.Anonymous.Cache;
                    if cache.Level == 3 {
                        let mask = cache.Anonymous.GroupMask.Mask;
                        l3_ccds.push((cache.CacheSize, mask));
                    }
                    offset += info.Size as usize;
                }
            }
        }
    }

    // Check for Intel Hybrid P-core / E-core architecture (multiple EfficiencyClass values)
    let min_eff = efficiency_levels.iter().map(|(e, _)| *e).min().unwrap_or(0);
    let max_eff = efficiency_levels.iter().map(|(e, _)| *e).max().unwrap_or(0);
    if max_eff > min_eff {
        let mut e_mask = 0usize;
        let mut e_cores = 0usize;
        let mut p_cores = 0usize;
        for &(eff, mask) in &efficiency_levels {
            if eff == min_eff {
                e_mask |= mask;
                e_cores += 1;
            } else {
                p_cores += 1;
            }
        }
        return (
            CpuTopologyKind::IntelHybrid { p_cores, e_cores },
            if e_mask != 0 { Some(e_mask) } else { None },
        );
    }

    // Check for AMD X3D 3D V-Cache (>= 64 MB L3 on a CCD, e.g. 96 MB on 7800X3D/7950X3D/9800X3D/9950X3D)
    if let Some(&(max_l3, _)) = l3_ccds.iter().max_by_key(|(sz, _)| *sz) {
        let max_mb = (max_l3 as usize) / (1024 * 1024);
        if max_mb >= 64 {
            // Dual-CCD X3D (e.g. 7900X3D / 7950X3D / 9900X3D / 9950X3D): pin app to the smaller-L3 frequency CCD!
            let mut freq_mask = 0usize;
            for &(sz, mask) in &l3_ccds {
                if sz < max_l3 {
                    freq_mask |= mask;
                }
            }
            if freq_mask != 0 {
                let freq_cores = freq_mask.count_ones() as usize;
                return (
                    CpuTopologyKind::AmdX3dDualCcd {
                        x3d_l3_mb: max_mb,
                        freq_ccd_cores: freq_cores,
                    },
                    Some(freq_mask),
                );
            }
            return (CpuTopologyKind::AmdX3dSingleCcd { l3_mb: max_mb }, None);
        }
    }

    (CpuTopologyKind::Standard, None)
}

#[cfg(windows)]
fn detect_windows_dxgi_gpus() -> Vec<GpuAdapterInfo> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };

    let mut out = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return out;
        };
        let mut idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(idx) {
            if let Ok(desc) = adapter.GetDesc1() {
                let is_sw = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;
                if !is_sw {
                    let end = desc
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.Description.len());
                    let name = String::from_utf16_lossy(&desc.Description[..end]);
                    let lower = name.to_ascii_lowercase();
                    let vendor = match desc.VendorId {
                        0x10DE => GpuVendor::Nvidia,
                        0x1002 => GpuVendor::Amd,
                        0x8086 => GpuVendor::Intel,
                        _ => GpuVendor::Other,
                    };
                    let vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
                    let is_igpu = match vendor {
                        GpuVendor::Intel => {
                            !lower.contains("arc a") && !lower.contains("arc b") && vram_mb <= 2048
                        }
                        GpuVendor::Amd => {
                            vram_mb <= 1024
                                || lower.contains("radeon(tm) graphics")
                                || lower.contains("vega")
                                || lower.contains("780m")
                                || lower.contains("890m")
                                || lower.contains("680m")
                        }
                        _ => false,
                    };
                    let supports_nvidia_vsr = vendor == GpuVendor::Nvidia && lower.contains("rtx");
                    let supports_nvidia_rtx_hdr = supports_nvidia_vsr;
                    let supports_intel_vsr = vendor == GpuVendor::Intel
                        && (lower.contains("iris")
                            || lower.contains("uhd")
                            || lower.contains("arc"));
                    let supports_av1_hw = match vendor {
                        GpuVendor::Nvidia => {
                            lower.contains("rtx 30")
                                || lower.contains("rtx 40")
                                || lower.contains("rtx 50")
                                || lower.contains("rtx 60")
                        }
                        GpuVendor::Intel => {
                            lower.contains("iris")
                                || lower.contains("arc")
                                || lower.contains("uhd")
                        }
                        GpuVendor::Amd => {
                            lower.contains("rx 6")
                                || lower.contains("rx 7")
                                || lower.contains("rx 9")
                                || lower.contains("780m")
                                || lower.contains("890m")
                                || lower.contains("680m")
                        }
                        _ => false,
                    };

                    out.push(GpuAdapterInfo {
                        adapter_index: idx,
                        name,
                        vendor,
                        dedicated_vram_mb: vram_mb,
                        is_igpu,
                        supports_nvidia_vsr,
                        supports_nvidia_rtx_hdr,
                        supports_intel_vsr,
                        supports_av1_hw,
                    });
                }
            }
            idx += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_local_hardware_and_selects_gaming_igpu_plan() {
        let hw = HardwareProfile::detect();
        assert!(hw.logical_cpus >= 1);
        println!("DETECTED HW: {}", hw.summary_line());

        // When gaming on a dual-GPU system (iGPU + dGPU), AutoGamingAware MUST pick the iGPU!
        if hw.igpu_index.is_some() && hw.dgpu_index.is_some() {
            let gaming_plan = hw.select_decode_plan(
                DecodeMode::AutoGamingAware,
                UpscaleMode::Auto,
                HdrMode::Auto,
                true,
                true,
            );
            let chosen_gpu = hw
                .gpus
                .iter()
                .find(|g| Some(g.adapter_index) == gaming_plan.adapter_index)
                .unwrap();
            assert!(
                chosen_gpu.is_igpu,
                "Expected gaming auto-plan to offload to iGPU, got {}",
                chosen_gpu.name
            );

            // When NOT gaming with RTX present, Auto selects NVIDIA VSR and preserves Auto HDR
            // (engaging RTX HDR on HDR10 streams without blowing out SDR), while explicit RTX HDR enables it!
            if hw.nvidia_rtx_index.is_some() {
                let normal_plan = hw.select_decode_plan(
                    DecodeMode::AutoGamingAware,
                    UpscaleMode::Auto,
                    HdrMode::Auto,
                    true,
                    false,
                );
                assert_eq!(normal_plan.effective_upscale, UpscaleMode::NvidiaVsr);
                assert_eq!(normal_plan.effective_hdr, HdrMode::Auto);

                let explicit_hdr = hw.select_decode_plan(
                    DecodeMode::AutoGamingAware,
                    UpscaleMode::Auto,
                    HdrMode::NvidiaRtxHdr,
                    true,
                    false,
                );
                assert_eq!(explicit_hdr.effective_hdr, HdrMode::NvidiaRtxHdr);
            }
        }
    }
}
