#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod discord_rpc;
mod fonts;
mod hardware;
mod hotkeys;
mod images;
mod model;
mod offline;
mod pip;
mod render;
mod tray;
mod ui;
mod video;
#[cfg(windows)]
mod video_gpu;
#[cfg(windows)]
mod video_upscale;
mod youtube;

#[cfg(windows)]
struct WinTimerPeriodGuard;

#[cfg(windows)]
impl WinTimerPeriodGuard {
    fn acquire() -> Self {
        #[link(name = "winmm")]
        extern "system" {
            fn timeBeginPeriod(uperiod: u32) -> u32;
        }
        unsafe {
            timeBeginPeriod(1);
        }
        Self
    }
}

#[cfg(windows)]
impl Drop for WinTimerPeriodGuard {
    fn drop(&mut self) {
        #[link(name = "winmm")]
        extern "system" {
            fn timeEndPeriod(uperiod: u32) -> u32;
        }
        unsafe {
            timeEndPeriod(1);
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    // Switch Windows OS timer resolution from 15.625ms -> 1ms so 60/120/144fps video pacing
    // and winit WaitUntil wakeups never overshoot by 15ms+!
    #[cfg(windows)]
    let _timer_guard = WinTimerPeriodGuard::acquire();

    // Detect Intel E-cores / AMD X3D CCDs / iGPU+dGPU immediately at startup
    let hw = hardware::HardwareProfile::detect();
    log::info!("Hardware profile: {}", hw.summary_line());

    // Keep Tokio async pool compact (2 threads) pinned to Intel E-cores / non-X3D CCD!
    let hw_for_pool = hw.clone();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("yt-async")
        .on_thread_start(move || {
            hardware::pin_current_thread_to_efficiency(&hw_for_pool);
        })
        .build()
        .expect("Failed creating Tokio runtime");

    ui::run_app(rt, hw);
}
