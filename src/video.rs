#![allow(dead_code)]
//! Hardware-aware, gaming-safe YouTube Video Engine supporting 144p–8K, 1080p Premium,
//! AV1 / VP9 / H.264, NVIDIA VSR, Intel VSR, RTX Video HDR, HDR10 ACES, FidelityFX CAS,
//! Lanczos3, and seamless live frame sharing with our Picture-in-Picture window!

use crate::audio::stream_source::HttpRangeMediaSource;
use crate::hardware::{ActiveDecodePlan, HardwareProfile};
use crate::model::{HdrMode, ResolvedVideoStream, UpscaleMode, VideoCodec};
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use parking_lot::Mutex;
use rusty_h264_common::YuvFrame;
use rusty_h264_decoder::Decoder as H264Decoder;
use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

#[derive(Debug, Clone)]
pub struct ActiveVideoStats {
    pub src_width: u32,
    pub src_height: u32,
    pub out_width: u32,
    pub out_height: u32,
    pub fps: u32,
    pub decoded_fps: f32,
    pub dropped_frames: u64,
    pub badge: String,
    pub codec: &'static str,
    pub is_hdr: bool,
    pub is_premium: bool,
    pub is_gpu: bool,
    pub adapter_name: String,
    pub upscale_label: String,
    pub vsr_hardware_active: bool,
    pub rtx_hdr_active: bool,
    pub gaming_optimized: bool,
    pub bitrate_kbps: u64,
}

/// Shared latest RGBA frame published by `VideoEngine` for BOTH the main player AND PiP window!
#[derive(Clone)]
pub struct SharedVideoFrame {
    pub image: Arc<ColorImage>,
    pub frame_seq: u64,
}

enum VideoCmd {
    StartOnline {
        generation: u64,
        candidates: Vec<ResolvedVideoStream>,
        plan: ActiveDecodePlan,
        start_pos_ms: u64,
    },
    StartLocal {
        generation: u64,
        path: PathBuf,
        plan: ActiveDecodePlan,
        start_pos_ms: u64,
    },
    Stop {
        generation: u64,
    },
    Seek {
        generation: u64,
        target_ms: u64,
    },
    Shutdown,
}

pub struct VideoEngine {
    cmd_tx: Sender<VideoCmd>,
    generation: Arc<AtomicU64>,
    cancel_current: Arc<Mutex<Arc<AtomicBool>>>,
    audio_pos_ms: Arc<AtomicU64>,
    audio_clock_anchor: Arc<Mutex<(u64, Instant)>>,
    audio_playing: Arc<AtomicBool>,
    wake_window: Arc<Mutex<Option<Arc<winit::window::Window>>>>,
    target_w: Arc<AtomicU32>,
    target_h: Arc<AtomicU32>,
    upscale_mode_u8: Arc<AtomicU8>,
    vsr_strength: Arc<AtomicU8>,
    cas_sharpness_bits: Arc<AtomicU32>,
    hdr_mode_u8: Arc<AtomicU8>,
    latest_frame: Arc<Mutex<Option<SharedVideoFrame>>>,
    active_stats: Arc<Mutex<Option<ActiveVideoStats>>>,
    buffered_frac_bits: Arc<AtomicU32>,
    active: Arc<AtomicBool>,
    texture: Option<TextureHandle>,
    uploaded_seq: u64,
    _worker: Option<thread::JoinHandle<()>>,
}

impl VideoEngine {
    pub fn new(http: reqwest::Client, rt: tokio::runtime::Handle, _hw: HardwareProfile) -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<VideoCmd>();
        let generation = Arc::new(AtomicU64::new(0));
        let cancel_current = Arc::new(Mutex::new(Arc::new(AtomicBool::new(false))));
        let audio_pos_ms = Arc::new(AtomicU64::new(0));
        let audio_clock_anchor = Arc::new(Mutex::new((0u64, Instant::now())));
        let audio_playing = Arc::new(AtomicBool::new(false));
        let wake_window: Arc<Mutex<Option<Arc<winit::window::Window>>>> = Arc::new(Mutex::new(None));
        let target_w = Arc::new(AtomicU32::new(1920));
        let target_h = Arc::new(AtomicU32::new(1080));
        let upscale_mode_u8 = Arc::new(AtomicU8::new(0));
        let vsr_strength = Arc::new(AtomicU8::new(2));
        let cas_sharpness_bits = Arc::new(AtomicU32::new(0.55_f32.to_bits()));
        let hdr_mode_u8 = Arc::new(AtomicU8::new(0));
        let latest_frame = Arc::new(Mutex::new(None));
        let active_stats = Arc::new(Mutex::new(None));
        let buffered_frac_bits = Arc::new(AtomicU32::new(0.0_f32.to_bits()));
        let active = Arc::new(AtomicBool::new(false));

        let g = Arc::clone(&generation);
        let c = Arc::clone(&cancel_current);
        let pos = Arc::clone(&audio_pos_ms);
        let anchor = Arc::clone(&audio_clock_anchor);
        let play = Arc::clone(&audio_playing);
        let wake = Arc::clone(&wake_window);
        let tw = Arc::clone(&target_w);
        let th = Arc::clone(&target_h);
        let um = Arc::clone(&upscale_mode_u8);
        let vs = Arc::clone(&vsr_strength);
        let cs = Arc::clone(&cas_sharpness_bits);
        let hm = Arc::clone(&hdr_mode_u8);
        let lf = Arc::clone(&latest_frame);
        let st = Arc::clone(&active_stats);
        let bf = Arc::clone(&buffered_frac_bits);
        let act = Arc::clone(&active);

        let worker = thread::Builder::new()
            .name("yt-video-engine".into())
            .spawn(move || {
                // Let Windows Thread Director schedule video decode/readback naturally on P-cores
                // for 1080p60/1440p60/4K60 so AVX2 GPU readback never bottlenecks on E-cores!
                video_worker_loop(cmd_rx, http, rt, g, c, pos, anchor, play, wake, tw, th, um, vs, cs, hm, lf, st, bf, act);
            })
            .expect("Failed spawning video thread");

        Self {
            cmd_tx,
            generation,
            cancel_current,
            audio_pos_ms,
            audio_clock_anchor,
            audio_playing,
            wake_window,
            target_w,
            target_h,
            upscale_mode_u8,
            vsr_strength,
            cas_sharpness_bits,
            hdr_mode_u8,
            latest_frame,
            active_stats,
            buffered_frac_bits,
            active,
            texture: None,
            uploaded_seq: 0,
            _worker: Some(worker),
        }
    }

    /// Register the main `winit` window so `VideoEngine` wakes the UI thread immediately
    /// when a decoded frame is ready (zero WaitUntil polling latency!).
    pub fn set_wake_window(&self, win: Arc<winit::window::Window>) {
        *self.wake_window.lock() = Some(win);
    }

    pub fn sync_audio_clock(&self, pos_ms: u64, is_playing: bool) {
        let prev = self.audio_pos_ms.swap(pos_ms, Ordering::Relaxed);
        if prev != pos_ms || !is_playing {
            *self.audio_clock_anchor.lock() = (pos_ms, Instant::now());
        }
        self.audio_playing.store(is_playing, Ordering::Relaxed);
    }

    /// Explicitly seek the active video decoder immediately (coalesced on rapid scrub drags!).
    pub fn seek_ms(&self, target_ms: u64) {
        let gen = self.generation.load(Ordering::SeqCst);
        self.audio_pos_ms.store(target_ms, Ordering::Relaxed);
        *self.audio_clock_anchor.lock() = (target_ms, Instant::now());
        let _ = self.cmd_tx.send(VideoCmd::Seek {
            generation: gen,
            target_ms,
        });
    }

    pub fn set_target_dimensions(&self, w: u32, h: u32) {
        self.target_w.store(w.clamp(240, 3840), Ordering::Relaxed);
        self.target_h.store(h.clamp(135, 2160), Ordering::Relaxed);
    }

    /// Dynamically toggle Upscaling (NVIDIA VSR / Intel VSR / CAS / Lanczos / Off) & HDR live
    /// without restarting the video stream!
    pub fn set_processing_options(
        &self,
        upscale: UpscaleMode,
        vsr_strength: u8,
        cas_sharpness: f32,
        hdr: HdrMode,
    ) {
        self.upscale_mode_u8.store(upscale_to_u8(upscale), Ordering::Relaxed);
        self.vsr_strength.store(vsr_strength.clamp(1, 4), Ordering::Relaxed);
        self.cas_sharpness_bits.store(cas_sharpness.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.hdr_mode_u8.store(hdr_to_u8(hdr), Ordering::Relaxed);
    }

    pub fn start_online(
        &mut self,
        candidates: Vec<ResolvedVideoStream>,
        plan: ActiveDecodePlan,
        start_pos_ms: u64,
    ) -> u64 {
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut cancel = self.cancel_current.lock();
            cancel.store(true, Ordering::SeqCst);
            *cancel = Arc::new(AtomicBool::new(false));
        }
        *self.latest_frame.lock() = None;
        *self.active_stats.lock() = None;
        // Keep existing `self.texture` on screen during seamless restarts (quality/fullscreen/PiP/adapter switch)
        // so video NEVER flashes back to the static thumbnail! (`stop()` clears `self.texture` on new videos.)
        self.uploaded_seq = 0;
        self.active.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(VideoCmd::StartOnline {
            generation: gen,
            candidates,
            plan,
            start_pos_ms,
        });
        gen
    }

    pub fn start_local(
        &mut self,
        path: PathBuf,
        plan: ActiveDecodePlan,
        start_pos_ms: u64,
    ) -> u64 {
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut cancel = self.cancel_current.lock();
            cancel.store(true, Ordering::SeqCst);
            *cancel = Arc::new(AtomicBool::new(false));
        }
        *self.latest_frame.lock() = None;
        *self.active_stats.lock() = None;
        // Keep existing `self.texture` on screen during seamless restarts (quality/fullscreen/PiP/adapter switch)
        // so video NEVER flashes back to the static thumbnail! (`stop()` clears `self.texture` on new videos.)
        self.uploaded_seq = 0;
        self.active.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(VideoCmd::StartLocal {
            generation: gen,
            path,
            plan,
            start_pos_ms,
        });
        gen
    }

    pub fn stop(&mut self) {
        let stop_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.cancel_current.lock().store(true, Ordering::SeqCst);
        self.active.store(false, Ordering::SeqCst);
        *self.latest_frame.lock() = None;
        *self.active_stats.lock() = None;
        self.texture = None;
        self.uploaded_seq = 0;
        let _ = self.cmd_tx.send(VideoCmd::Stop { generation: stop_gen });
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn active_stats(&self) -> Option<ActiveVideoStats> {
        self.active_stats.lock().clone()
    }

    pub fn buffered_fraction(&self) -> f32 {
        f32::from_bits(self.buffered_frac_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    /// Clone a lightweight `Arc` handle to the latest decoded frame for the PiP window (zero pixel copy!).
    pub fn latest_shared_frame(&self) -> Option<SharedVideoFrame> {
        self.latest_frame.lock().clone()
    }

    /// Upload the latest frame into the main window's `egui::TextureHandle`.
    pub fn poll_texture(&mut self, ctx: &Context) -> bool {
        let pending = {
            let guard = self.latest_frame.lock();
            match guard.as_ref() {
                Some(f) if f.frame_seq != self.uploaded_seq => Some(f.clone()),
                _ => None,
            }
        };
        if let Some(frame) = pending {
            self.uploaded_seq = frame.frame_seq;
            let img = egui::ImageData::Color(Arc::clone(&frame.image));
            if let Some(ref mut tex) = self.texture {
                tex.set(img, TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture(
                    "yt_active_video_frame",
                    img,
                    TextureOptions::LINEAR,
                ));
            }
            return true;
        }
        false
    }

    pub fn current_texture(&self) -> Option<&TextureHandle> {
        self.texture.as_ref()
    }
}

impl Drop for VideoEngine {
    fn drop(&mut self) {
        self.cancel_current.lock().store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(VideoCmd::Shutdown);
    }
}

fn upscale_to_u8(m: UpscaleMode) -> u8 {
    match m {
        UpscaleMode::Auto => 0,
        UpscaleMode::Off => 1,
        UpscaleMode::NvidiaVsr => 2,
        UpscaleMode::IntelVsr => 3,
        UpscaleMode::FidelityFxCas => 4,
        UpscaleMode::SharpLanczos => 5,
    }
}

fn upscale_from_u8(v: u8) -> UpscaleMode {
    match v {
        1 => UpscaleMode::Off,
        2 => UpscaleMode::NvidiaVsr,
        3 => UpscaleMode::IntelVsr,
        4 => UpscaleMode::FidelityFxCas,
        5 => UpscaleMode::SharpLanczos,
        _ => UpscaleMode::Auto,
    }
}

fn hdr_to_u8(m: HdrMode) -> u8 {
    match m {
        HdrMode::Auto => 0,
        HdrMode::NvidiaRtxHdr => 1,
        HdrMode::Hdr10ToneMap => 2,
        HdrMode::Off => 3,
    }
}

fn hdr_from_u8(v: u8) -> HdrMode {
    match v {
        1 => HdrMode::NvidiaRtxHdr,
        2 => HdrMode::Hdr10ToneMap,
        3 => HdrMode::Off,
        _ => HdrMode::Auto,
    }
}

enum ActiveBackend {
    #[cfg(windows)]
    Gpu {
        generation: u64,
        decoder: crate::video_gpu::MfGpuDecoder,
        queued_frame: Option<crate::video_gpu::GpuDecodedFrame>,
        last_pts_ms: u64,
        frame_seq: u64,
        dropped_frames: u64,
        fps_window_start: Instant,
        fps_window_count: u32,
    },
    Cpu(ActiveCpuVideo),
}

impl ActiveBackend {
    fn generation(&self) -> u64 {
        match self {
            #[cfg(windows)]
            ActiveBackend::Gpu { generation, .. } => *generation,
            ActiveBackend::Cpu(v) => v.generation,
        }
    }
    fn last_pts_ms(&self) -> u64 {
        match self {
            #[cfg(windows)]
            ActiveBackend::Gpu { last_pts_ms, .. } => *last_pts_ms,
            ActiveBackend::Cpu(v) => v.last_pts_ms,
        }
    }
}

struct ActiveCpuVideo {
    generation: u64,
    format: Box<dyn FormatReader>,
    track_id: u32,
    time_base: TimeBase,
    nal_len_size: usize,
    sps_pps_annex_b: Vec<u8>,
    decoder: H264Decoder,
    annex_buf: Vec<u8>,
    reorder: BTreeMap<(u64, i32), YuvFrame>,
    pts_queue: VecDeque<u64>,
    gop_id: u64,
    last_pts_ms: u64,
    frame_seq: u64,
    eof: bool,
}

#[allow(clippy::too_many_arguments)]
fn video_worker_loop(
    cmd_rx: Receiver<VideoCmd>,
    http: reqwest::Client,
    rt: tokio::runtime::Handle,
    generation: Arc<AtomicU64>,
    cancel_current: Arc<Mutex<Arc<AtomicBool>>>,
    audio_pos_ms: Arc<AtomicU64>,
    audio_clock_anchor: Arc<Mutex<(u64, Instant)>>,
    audio_playing: Arc<AtomicBool>,
    wake_window: Arc<Mutex<Option<Arc<winit::window::Window>>>>,
    target_w: Arc<AtomicU32>,
    target_h: Arc<AtomicU32>,
    upscale_mode_u8: Arc<AtomicU8>,
    vsr_strength: Arc<AtomicU8>,
    cas_sharpness_bits: Arc<AtomicU32>,
    hdr_mode_u8: Arc<AtomicU8>,
    latest_frame: Arc<Mutex<Option<SharedVideoFrame>>>,
    active_stats: Arc<Mutex<Option<ActiveVideoStats>>>,
    buffered_frac_bits: Arc<AtomicU32>,
    active_flag: Arc<AtomicBool>,
) {
    let smooth_audio_ms = || -> u64 {
        let playing = audio_playing.load(Ordering::Relaxed);
        let (base_ms, at) = *audio_clock_anchor.lock();
        if playing {
            base_ms.saturating_add((at.elapsed().as_millis() as u64).min(55))
        } else {
            audio_pos_ms.load(Ordering::Relaxed)
        }
    };
    let notify_ui = || {
        if let Some(ref win) = *wake_window.lock() {
            win.request_redraw();
        }
    };
    let mut active: Option<ActiveBackend> = None;
    let mut last_online: Option<(u64, Vec<ResolvedVideoStream>, ActiveDecodePlan)> = None;
    let mut last_seek_at = Instant::now() - Duration::from_secs(5);
    let mut last_published_at = Instant::now();
    let mut consecutive_read_errors: u32 = 0;

    #[cfg(windows)]
    crate::video_gpu::prewarm_mf_runtime();

    #[cfg(windows)]
    let read_gpu_params = || crate::video_gpu::GpuFrameParams {
        target_w: target_w.load(Ordering::Relaxed),
        target_h: target_h.load(Ordering::Relaxed),
        upscale: upscale_from_u8(upscale_mode_u8.load(Ordering::Relaxed)),
        vsr_strength: vsr_strength.load(Ordering::Relaxed),
        cas_sharpness: f32::from_bits(cas_sharpness_bits.load(Ordering::Relaxed)),
        hdr_mode: hdr_from_u8(hdr_mode_u8.load(Ordering::Relaxed)),
    };

    #[cfg(windows)]
    let mut standby_gpu_ctx: Option<(crate::video_gpu::ReusableGpuCtx, Instant)> = None;
    let mut pending_cmd: Option<VideoCmd> = None;

    loop {
        let cmd_opt = if let Some(c) = pending_cmd.take() {
            Some(c)
        } else if active.is_none() {
            #[cfg(windows)]
            if let Some((_, stashed_at)) = standby_gpu_ctx.as_ref() {
                let rem = Duration::from_secs(30).saturating_sub(stashed_at.elapsed());
                if rem.is_zero() {
                    // Auto-release standby GPU context after 30s idle -> 0 MB VRAM!
                    standby_gpu_ctx = None;
                    match cmd_rx.recv() {
                        Ok(c) => Some(c),
                        Err(_) => break,
                    }
                } else {
                    match cmd_rx.recv_timeout(rem) {
                        Ok(c) => Some(c),
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                            standby_gpu_ctx = None;
                            continue;
                        }
                        Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                    }
                }
            } else {
                match cmd_rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                }
            }
            #[cfg(not(windows))]
            match cmd_rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        } else {
            cmd_rx.try_recv().ok()
        };

        if let Some(cmd) = cmd_opt {
            match cmd {
                VideoCmd::Shutdown => break,
                VideoCmd::Seek {
                    generation: seek_gen,
                    mut target_ms,
                } => {
                    // Coalesce rapid scrub-drag seeks to the latest timestamp!
                    while let Ok(next_cmd) = cmd_rx.try_recv() {
                        match next_cmd {
                            VideoCmd::Seek {
                                generation: g2,
                                target_ms: t2,
                            } if g2 == seek_gen => {
                                target_ms = t2;
                            }
                            other => {
                                pending_cmd = Some(other);
                                break;
                            }
                        }
                    }
                    if seek_gen == generation.load(Ordering::SeqCst) {
                        if let Some(ref mut backend) = active {
                            last_seek_at = Instant::now();
                            consecutive_read_errors = 0;
                            if seek_backend(backend, target_ms) {
                                publish_initial(
                                    backend,
                                    target_ms,
                                    &latest_frame,
                                    &active_stats,
                                    &target_w,
                                    &target_h,
                                    &upscale_mode_u8,
                                    &vsr_strength,
                                    &cas_sharpness_bits,
                                    &hdr_mode_u8,
                                );
                                last_published_at = Instant::now();
                            }
                        }
                    }
                    continue;
                }
                VideoCmd::Stop { generation: stop_gen } => {
                    // Stash warm D3D11/VideoProcessor context for up to 30s so returning to Home
                    // and clicking the next video opens with 0 ms GPU init (auto-drops to 0 MB VRAM after 30s!).
                    #[cfg(windows)]
                    if let Some(ActiveBackend::Gpu { decoder, .. }) = active.take() {
                        standby_gpu_ctx = Some((decoder.into_reusable(), Instant::now()));
                    } else {
                        active = None;
                    }
                    #[cfg(not(windows))]
                    {
                        active = None;
                    }
                    last_online = None;
                    *active_stats.lock() = None;
                    // Only clear active_flag if no newer StartOnline/StartLocal has superseded this Stop!
                    if stop_gen == generation.load(Ordering::SeqCst) {
                        active_flag.store(false, Ordering::SeqCst);
                    }
                    continue;
                }
                VideoCmd::StartOnline {
                    generation: gen,
                    candidates,
                    plan,
                    start_pos_ms,
                } => {
                    if gen != generation.load(Ordering::SeqCst) {
                        continue;
                    }
                    // Recycle the warm D3D11 device + VideoProcessor across video/Short switches OR from 30s standby!
                    #[cfg(windows)]
                    let reusable_ctx = match active.take() {
                        Some(ActiveBackend::Gpu { decoder, .. }) => {
                            standby_gpu_ctx = None;
                            Some(decoder.into_reusable())
                        }
                        _ => standby_gpu_ctx.take().map(|(c, _)| c),
                    };
                    #[cfg(not(windows))]
                    let reusable_ctx = ();
                    last_online = Some((gen, candidates.clone(), plan.clone()));
                    let cancel = Arc::clone(&cancel_current.lock());
                    #[cfg(windows)]
                    let gp = read_gpu_params();
                    #[cfg(not(windows))]
                    let gp = ();
                    match open_best_online_backend(
                        gen,
                        &candidates,
                        &plan,
                        &http,
                        &rt,
                        cancel,
                        start_pos_ms,
                        gp,
                        reusable_ctx,
                        &generation,
                    ) {
                        Ok((mut backend, stats)) => {
                            if gen != generation.load(Ordering::SeqCst) {
                                continue;
                            }
                            *active_stats.lock() = Some(stats);
                            publish_initial(&mut backend, start_pos_ms, &latest_frame, &active_stats, &target_w, &target_h, &upscale_mode_u8, &vsr_strength, &cas_sharpness_bits, &hdr_mode_u8);
                            active = Some(backend);
                        }
                        Err(e) => {
                            log::warn!("Video open failed: {e}");
                            if gen == generation.load(Ordering::SeqCst) {
                                *active_stats.lock() = None;
                                active_flag.store(false, Ordering::SeqCst);
                            }
                        }
                    }
                    continue;
                }
                VideoCmd::StartLocal {
                    generation: gen,
                    path,
                    plan,
                    start_pos_ms,
                } => {
                    if gen != generation.load(Ordering::SeqCst) {
                        continue;
                    }
                    active = None;
                    #[cfg(windows)]
                    {
                        let gp = read_gpu_params();
                        match crate::video_gpu::MfGpuDecoder::open_local_file(
                            &path,
                            plan.adapter_index,
                            plan.adapter_vendor,
                            start_pos_ms,
                        ) {
                            Ok(mut dec) => {
                                if let Ok(Some(first)) = dec.read_next_frame(&gp, start_pos_ms) {
                                    let stats = ActiveVideoStats {
                                        src_width: dec.width,
                                        src_height: dec.height,
                                        out_width: first.image.size[0] as u32,
                                        out_height: first.image.size[1] as u32,
                                        fps: 30,
                                        decoded_fps: 30.0,
                                        dropped_frames: 0,
                                        badge: crate::model::VideoQuality::short_badge(dec.height, false, false),
                                        codec: "LOCAL",
                                        is_hdr: false,
                                        is_premium: false,
                                        is_gpu: true,
                                        adapter_name: plan.adapter_name.clone(),
                                        upscale_label: plan.effective_upscale.label().to_string(),
                                        vsr_hardware_active: first.vsr_active,
                                        rtx_hdr_active: first.rtx_hdr_active,
                                        gaming_optimized: plan.gaming_detected,
                                        bitrate_kbps: 0,
                                    };
                                    let pts = first.pts_ms;
                                    *active_stats.lock() = Some(stats);
                                    let mut backend = ActiveBackend::Gpu {
                                        generation: gen,
                                        decoder: dec,
                                        queued_frame: Some(first),
                                        last_pts_ms: pts,
                                        frame_seq: 0,
                                        dropped_frames: 0,
                                        fps_window_start: Instant::now(),
                                        fps_window_count: 0,
                                    };
                                    publish_initial(&mut backend, start_pos_ms, &latest_frame, &active_stats, &target_w, &target_h, &upscale_mode_u8, &vsr_strength, &cas_sharpness_bits, &hdr_mode_u8);
                                    active = Some(backend);
                                }
                            }
                            Err(e) => {
                                log::warn!("Local video open failed: {e}");
                                if gen == generation.load(Ordering::SeqCst) {
                                    active_flag.store(false, Ordering::SeqCst);
                                }
                            }
                        }
                    }
                    continue;
                }
            }
        }

        let Some(ref mut backend) = active else {
            continue;
        };
        if backend.generation() != generation.load(Ordering::SeqCst) {
            active = None;
            continue;
        }

        let cur_audio_ms = audio_pos_ms.load(Ordering::Relaxed);
        let is_playing = audio_playing.load(Ordering::Relaxed);

        if !is_playing {
            let drift = cur_audio_ms.abs_diff(backend.last_pts_ms());
            if drift > 900 && last_seek_at.elapsed() >= Duration::from_millis(300) {
                last_seek_at = Instant::now();
                if seek_backend(backend, cur_audio_ms) {
                    publish_initial(backend, cur_audio_ms, &latest_frame, &active_stats, &target_w, &target_h, &upscale_mode_u8, &vsr_strength, &cas_sharpness_bits, &hdr_mode_u8);
                }
            } else {
                thread::sleep(Duration::from_millis(25));
            }
            continue;
        }

        let looped_wrap = cur_audio_ms < 600 && backend.last_pts_ms() > 800;
        let backward_seek = cur_audio_ms + 280 < backend.last_pts_ms();
        // YouTube DASH GOPs are ~5.12s: only trigger a forward seek on a genuine >6.5s user jump
        // (with a 2.5s cooldown) so seeking to a 5s keyframe NEVER traps the decoder in an infinite
        // seek-to-keyframe freeze loop while audio continues!
        let forward_jump = cur_audio_ms > backend.last_pts_ms() + 6_500;
        let should_seek = looped_wrap
            || (backward_seek && last_seek_at.elapsed() >= Duration::from_millis(350))
            || (forward_jump && last_seek_at.elapsed() >= Duration::from_millis(2_500));
        if should_seek {
            last_seek_at = Instant::now();
            consecutive_read_errors = 0;
            let seeked = seek_backend(backend, cur_audio_ms);
            if seeked {
                publish_initial(
                    backend,
                    cur_audio_ms,
                    &latest_frame,
                    &active_stats,
                    &target_w,
                    &target_h,
                    &upscale_mode_u8,
                    &vsr_strength,
                    &cas_sharpness_bits,
                    &hdr_mode_u8,
                );
                last_published_at = Instant::now();
            }
            if looped_wrap {
                // Fallback for streams whose GPU/CPU demuxer cannot seek(0) after EOS:
                // reopen cleanly at 0ms in-place so Shorts video ALWAYS loops seamlessly!
                let still_eof = match backend {
                    #[cfg(windows)]
                    ActiveBackend::Gpu { decoder, .. } => decoder.eof,
                    ActiveBackend::Cpu(v) => v.eof,
                };
                if !seeked || still_eof {
                    if let Some((gen, ref cands, ref plan)) = last_online {
                        if gen == generation.load(Ordering::SeqCst) {
                            let cancel = Arc::clone(&cancel_current.lock());
                            #[cfg(windows)]
                            let gp = read_gpu_params();
                            #[cfg(not(windows))]
                            let gp = ();
                            #[cfg(windows)]
                            let reusable_ctx = None;
                            #[cfg(not(windows))]
                            let reusable_ctx = ();
                            if let Ok((mut fresh, stats)) = open_best_online_backend(
                                gen,
                                cands,
                                plan,
                                &http,
                                &rt,
                                cancel,
                                0,
                                gp,
                                reusable_ctx,
                                &generation,
                            ) {
                                *active_stats.lock() = Some(stats);
                                publish_initial(
                                    &mut fresh,
                                    0,
                                    &latest_frame,
                                    &active_stats,
                                    &target_w,
                                    &target_h,
                                    &upscale_mode_u8,
                                    &vsr_strength,
                                    &cas_sharpness_bits,
                                    &hdr_mode_u8,
                                );
                                *backend = fresh;
                            }
                        }
                    }
                }
            }
        }

        match backend {
            #[cfg(windows)]
            ActiveBackend::Gpu {
                decoder,
                queued_frame,
                last_pts_ms,
                frame_seq,
                dropped_frames,
                fps_window_start,
                fps_window_count,
                ..
            } => {
                buffered_frac_bits.store(decoder.buffered_fraction().to_bits(), Ordering::Relaxed);
                if queued_frame.is_none() && !decoder.eof {
                    let gp = read_gpu_params();
                    let now_ms = audio_pos_ms.load(Ordering::Relaxed);
                    // If video fell >110ms behind audio, skip GPU processing & CPU readback on
                    // late frames inside DXVA VRAM so playback snaps straight back to full FPS!
                    let skip_before = if now_ms > *last_pts_ms + 110 {
                        now_ms.saturating_sub(35)
                    } else {
                        0
                    };
                    match decoder.read_next_frame(&gp, skip_before) {
                        Ok(Some(f)) => {
                            consecutive_read_errors = 0;
                            *queued_frame = Some(f);
                        }
                        Ok(None) => {
                            thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                        Err(e) => {
                            consecutive_read_errors += 1;
                            log::warn!("GPU frame read error ({consecutive_read_errors}): {e}");
                            if consecutive_read_errors >= 5 {
                                consecutive_read_errors = 0;
                                if let Some((gen, ref cands, ref plan)) = last_online {
                                    if gen == generation.load(Ordering::SeqCst) {
                                        let cancel = Arc::clone(&cancel_current.lock());
                                        if let Ok((mut fresh, stats)) = open_best_online_backend(
                                            gen,
                                            cands,
                                            plan,
                                            &http,
                                            &rt,
                                            cancel,
                                            cur_audio_ms,
                                            gp,
                                            None,
                                            &generation,
                                        ) {
                                            *active_stats.lock() = Some(stats);
                                            publish_initial(
                                                &mut fresh,
                                                cur_audio_ms,
                                                &latest_frame,
                                                &active_stats,
                                                &target_w,
                                                &target_h,
                                                &upscale_mode_u8,
                                                &vsr_strength,
                                                &cas_sharpness_bits,
                                                &hdr_mode_u8,
                                            );
                                            *backend = fresh;
                                            last_published_at = Instant::now();
                                            continue;
                                        }
                                    }
                                }
                            }
                            thread::sleep(Duration::from_millis(25));
                            continue;
                        }
                    }
                }
                let Some(ref f) = queued_frame else {
                    thread::sleep(Duration::from_millis(if decoder.eof { 6 } else { 10 }));
                    continue;
                };
                let now_audio_ms = smooth_audio_ms();
                if f.pts_ms > now_audio_ms + 3 {
                    let diff = f.pts_ms - now_audio_ms;
                    if diff > 4 {
                        thread::sleep(Duration::from_millis((diff - 2).min(6)));
                    } else {
                        thread::yield_now();
                    }
                    continue;
                }
                let frame = queued_frame.take().unwrap();
                *last_pts_ms = frame.pts_ms;
                // Drop late frames to catch up, but ALWAYS publish at least every 140ms so video
                // never appears frozen during a keyframe catch-up!
                if now_audio_ms > frame.pts_ms + 90
                    && !decoder.eof
                    && last_published_at.elapsed() < Duration::from_millis(140)
                {
                    *dropped_frames += 1;
                    continue;
                }
                last_published_at = Instant::now();
                *frame_seq += 1;
                *fps_window_count += 1;
                let ow = frame.image.size[0] as u32;
                let oh = frame.image.size[1] as u32;
                let vsr_on = frame.vsr_active;
                let hdr_on = frame.rtx_hdr_active;
                let up_name = frame.upscaler_name;
                *latest_frame.lock() = Some(SharedVideoFrame {
                    image: Arc::new(frame.image),
                    frame_seq: *frame_seq,
                });
                notify_ui();

                if fps_window_start.elapsed() >= Duration::from_secs(1) {
                    let elapsed = fps_window_start.elapsed().as_secs_f32().max(0.1);
                    let cur_fps = *fps_window_count as f32 / elapsed;
                    *fps_window_start = Instant::now();
                    *fps_window_count = 0;
                    if let Some(ref mut st) = *active_stats.lock() {
                        st.decoded_fps = cur_fps;
                        st.dropped_frames = *dropped_frames;
                        st.out_width = ow;
                        st.out_height = oh;
                        st.vsr_hardware_active = vsr_on;
                        st.rtx_hdr_active = hdr_on;
                        st.upscale_label = up_name.to_string();
                    }
                }
            }
            ActiveBackend::Cpu(v) => {
                while v.reorder.len() < 8 && !v.eof {
                    if !decode_one_cpu_packet(v) {
                        break;
                    }
                    if v.generation != generation.load(Ordering::SeqCst) {
                        break;
                    }
                }
                let Some(&pts_ms) = v.pts_queue.front() else {
                    if v.eof {
                        thread::sleep(Duration::from_millis(20));
                    }
                    continue;
                };
                let now_audio_ms = audio_pos_ms.load(Ordering::Relaxed);
                if pts_ms > now_audio_ms + 8 {
                    let wait_ms = (pts_ms - now_audio_ms).min(12);
                    thread::sleep(Duration::from_millis(wait_ms));
                    continue;
                }
                if let Some((pts, frame)) = pop_cpu_frame(v) {
                    v.last_pts_ms = pts;
                    if now_audio_ms > pts + 70 && !v.reorder.is_empty() {
                        v.decoder.recycle_frame(frame);
                    } else {
                        publish_cpu_frame(v, frame, &latest_frame);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn open_best_online_backend(
    generation: u64,
    candidates: &[ResolvedVideoStream],
    plan: &ActiveDecodePlan,
    http: &reqwest::Client,
    rt: &tokio::runtime::Handle,
    cancel: Arc<AtomicBool>,
    start_pos_ms: u64,
    #[cfg(windows)] gp: crate::video_gpu::GpuFrameParams,
    #[cfg(not(windows))] _gp: (),
    #[cfg(windows)] mut reusable_ctx: Option<crate::video_gpu::ReusableGpuCtx>,
    #[cfg(not(windows))] _reusable_ctx: (),
    gen_atomic: &Arc<AtomicU64>,
) -> Result<(ActiveBackend, ActiveVideoStats), String> {
    let mut last_err = "No video formats available".to_string();

    #[cfg(windows)]
    if !plan.use_cpu_only {
        static AV1_MF_FAILED: AtomicBool = AtomicBool::new(false);
        static VP9_MF_FAILED: AtomicBool = AtomicBool::new(false);
        let mut skip_av1 = AV1_MF_FAILED.load(Ordering::Relaxed);
        let mut skip_vp9 = VP9_MF_FAILED.load(Ordering::Relaxed);

        for stream in candidates {
            if generation != gen_atomic.load(Ordering::SeqCst) {
                return Err("Cancelled".to_string());
            }
            match stream.codec {
                VideoCodec::Av1 if skip_av1 => continue,
                VideoCodec::Vp9 if skip_vp9 => continue,
                _ => {}
            }
            match crate::video_gpu::MfGpuDecoder::open_stream_with_ctx(
                stream,
                http,
                rt,
                Arc::clone(&cancel),
                plan.adapter_index,
                plan.adapter_vendor,
                start_pos_ms,
                reusable_ctx.take(),
            ) {
                Ok(mut dec) => match dec.read_next_frame(&gp, start_pos_ms) {
                    Ok(Some(first)) => {
                        let stats = ActiveVideoStats {
                            src_width: dec.width.max(stream.width),
                            src_height: dec.height.max(stream.height),
                            out_width: first.image.size[0] as u32,
                            out_height: first.image.size[1] as u32,
                            fps: stream.fps,
                            decoded_fps: stream.fps as f32,
                            dropped_frames: 0,
                            badge: stream.badge(),
                            codec: stream.codec.label(),
                            is_hdr: stream.is_hdr,
                            is_premium: stream.is_premium_bitrate,
                            is_gpu: true,
                            adapter_name: plan.adapter_name.clone(),
                            upscale_label: first.upscaler_name.to_string(),
                            vsr_hardware_active: first.vsr_active,
                            rtx_hdr_active: first.rtx_hdr_active,
                            gaming_optimized: plan.gaming_detected,
                            bitrate_kbps: stream.bitrate / 1000,
                        };
                        let pts = first.pts_ms;
                        return Ok((
                            ActiveBackend::Gpu {
                                generation,
                                decoder: dec,
                                queued_frame: Some(first),
                                last_pts_ms: pts,
                                frame_seq: 0,
                                dropped_frames: 0,
                                fps_window_start: Instant::now(),
                                fps_window_count: 0,
                            },
                            stats,
                        ));
                    }
                    Ok(None) => {
                        reusable_ctx = Some(dec.into_reusable());
                        last_err = format!("Empty GPU stream for {}", stream.codec.label());
                    }
                    Err(e) => {
                        reusable_ctx = Some(dec.into_reusable());
                        last_err = format!("GPU {} {}p read: {e}", stream.codec.label(), stream.height);
                    }
                },
                Err((e, returned_ctx)) => {
                    reusable_ctx = returned_ctx;
                    if e.contains("MFCreateSourceReaderFromByteStream") || e.contains("SetCurrentMediaType") {
                        match stream.codec {
                            VideoCodec::Av1 => {
                                skip_av1 = true;
                                AV1_MF_FAILED.store(true, Ordering::Relaxed);
                            }
                            VideoCodec::Vp9 => {
                                skip_vp9 = true;
                                VP9_MF_FAILED.store(true, Ordering::Relaxed);
                            }
                            _ => {}
                        }
                    }
                    last_err = format!("GPU {} {}p open: {e}", stream.codec.label(), stream.height);
                }
            }
        }
    }

    // Pure-Rust CPU H.264 Efficiency fallback (0 MB VRAM!)
    for stream in candidates.iter().filter(|s| s.codec == VideoCodec::H264) {
        if generation != gen_atomic.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        match open_cpu_h264_decoder(generation, stream, http, rt, Arc::clone(&cancel), start_pos_ms) {
            Ok(cpu) => {
                let stats = ActiveVideoStats {
                    src_width: stream.width,
                    src_height: stream.height,
                    out_width: stream.width,
                    out_height: stream.height,
                    fps: stream.fps,
                    decoded_fps: stream.fps as f32,
                    dropped_frames: 0,
                    badge: stream.badge(),
                    codec: "H.264",
                    is_hdr: false,
                    is_premium: stream.is_premium_bitrate,
                    is_gpu: false,
                    adapter_name: "CPU Efficiency Cores".to_string(),
                    upscale_label: "Off".to_string(),
                    vsr_hardware_active: false,
                    rtx_hdr_active: false,
                    gaming_optimized: plan.gaming_detected,
                    bitrate_kbps: stream.bitrate / 1000,
                };
                return Ok((ActiveBackend::Cpu(cpu), stats));
            }
            Err(e) => last_err = e,
        }
    }

    Err(last_err)
}

#[allow(clippy::too_many_arguments)]
fn publish_initial(
    backend: &mut ActiveBackend,
    target_pts_ms: u64,
    latest_frame: &Arc<Mutex<Option<SharedVideoFrame>>>,
    _active_stats: &Arc<Mutex<Option<ActiveVideoStats>>>,
    target_w: &Arc<AtomicU32>,
    target_h: &Arc<AtomicU32>,
    upscale_mode_u8: &Arc<AtomicU8>,
    vsr_strength: &Arc<AtomicU8>,
    cas_sharpness_bits: &Arc<AtomicU32>,
    hdr_mode_u8: &Arc<AtomicU8>,
) {
    match backend {
        #[cfg(windows)]
        ActiveBackend::Gpu {
            decoder,
            queued_frame,
            last_pts_ms,
            frame_seq,
            ..
        } => {
            let gp = crate::video_gpu::GpuFrameParams {
                target_w: target_w.load(Ordering::Relaxed),
                target_h: target_h.load(Ordering::Relaxed),
                upscale: upscale_from_u8(upscale_mode_u8.load(Ordering::Relaxed)),
                vsr_strength: vsr_strength.load(Ordering::Relaxed),
                cas_sharpness: f32::from_bits(cas_sharpness_bits.load(Ordering::Relaxed)),
                hdr_mode: hdr_from_u8(hdr_mode_u8.load(Ordering::Relaxed)),
            };
            let frame_opt = queued_frame
                .take()
                .or_else(|| decoder.read_next_frame(&gp, target_pts_ms).ok().flatten());
            if let Some(frame) = frame_opt {
                *last_pts_ms = frame.pts_ms;
                *frame_seq += 1;
                *latest_frame.lock() = Some(SharedVideoFrame {
                    image: Arc::new(frame.image),
                    frame_seq: *frame_seq,
                });
            }
        }
        ActiveBackend::Cpu(v) => {
            let _ = (target_w, target_h, upscale_mode_u8, vsr_strength, cas_sharpness_bits, hdr_mode_u8);
            for _ in 0..10 {
                if !decode_one_cpu_packet(v) {
                    break;
                }
                if let Some((pts, frame)) = pop_cpu_frame(v) {
                    v.last_pts_ms = pts;
                    publish_cpu_frame(v, frame, latest_frame);
                    break;
                }
            }
        }
    }
}

fn seek_backend(backend: &mut ActiveBackend, target_ms: u64) -> bool {
    match backend {
        #[cfg(windows)]
        ActiveBackend::Gpu {
            decoder,
            queued_frame,
            last_pts_ms,
            ..
        } => {
            let ok = decoder.seek(target_ms);
            if ok {
                *queued_frame = None;
                *last_pts_ms = target_ms;
            }
            ok
        }
        ActiveBackend::Cpu(v) => {
            let ok = v
                .format
                .seek(
                    SeekMode::Coarse,
                    SeekTo::Time {
                        time: Time::from_millis_u64(target_ms),
                        track_id: Some(v.track_id),
                    },
                )
                .is_ok();
            if ok {
                v.decoder = H264Decoder::new();
                let _ = v.decoder.decode(&v.sps_pps_annex_b);
                v.reorder.clear();
                v.pts_queue.clear();
                v.gop_id += 1;
                v.last_pts_ms = target_ms;
                v.eof = false;
            }
            ok
        }
    }
}

fn open_cpu_h264_decoder(
    generation: u64,
    stream: &ResolvedVideoStream,
    http: &reqwest::Client,
    rt: &tokio::runtime::Handle,
    cancel: Arc<AtomicBool>,
    start_pos_ms: u64,
) -> Result<ActiveCpuVideo, String> {
    let src = HttpRangeMediaSource::open_for_video(
        http.clone(),
        rt.clone(),
        stream.url.clone(),
        stream.user_agent.clone(),
        stream.content_length,
        cancel,
    )?;
    let mut hint = Hint::new();
    hint.with_extension("mp4");
    let mss = MediaSourceStream::new(Box::new(src), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("CPU MP4 probe failed: {e}"))?;
    let track = format
        .default_track(TrackType::Video)
        .ok_or_else(|| "No video track".to_string())?;
    let track_id = track.id;
    let time_base = track.time_base.unwrap_or_else(|| {
        TimeBase::new(NonZeroU32::new(1).unwrap(), NonZeroU32::new(90_000).unwrap())
    });
    let extra_data = match track.codec_params.as_ref() {
        Some(CodecParameters::Video(vp)) => vp
            .extra_data
            .iter()
            .find(|e| e.data.first() == Some(&1))
            .or_else(|| vp.extra_data.first())
            .map(|e| e.data.as_ref())
            .unwrap_or(&[]),
        _ => return Err("Missing codec params".to_string()),
    };
    let (nal_len_size, sps_pps_annex_b) = parse_avcc_to_annex_b(extra_data)
        .ok_or_else(|| "Invalid avcC".to_string())?;
    let mut decoder = H264Decoder::new();
    let _ = decoder.decode(&sps_pps_annex_b);
    if start_pos_ms > 500 {
        let _ = format.seek(
            SeekMode::Coarse,
            SeekTo::Time {
                time: Time::from_millis_u64(start_pos_ms),
                track_id: Some(track_id),
            },
        );
    }
    Ok(ActiveCpuVideo {
        generation,
        format,
        track_id,
        time_base,
        nal_len_size,
        sps_pps_annex_b,
        decoder,
        annex_buf: Vec::with_capacity(128 * 1024),
        reorder: BTreeMap::new(),
        pts_queue: VecDeque::with_capacity(16),
        gop_id: 0,
        last_pts_ms: start_pos_ms,
        frame_seq: 0,
        eof: false,
    })
}

fn decode_one_cpu_packet(v: &mut ActiveCpuVideo) -> bool {
    loop {
        match v.format.next_packet() {
            Ok(Some(pkt)) => {
                if pkt.track_id != v.track_id {
                    continue;
                }
                let pts_ms = v
                    .time_base
                    .calc_time(pkt.pts)
                    .map(|t| t.as_millis().max(0) as u64)
                    .unwrap_or(v.last_pts_ms);
                let is_idr = avcc_packet_to_annex_b(&pkt.data, v.nal_len_size, &mut v.annex_buf);
                if v.annex_buf.is_empty() {
                    continue;
                }
                if is_idr && !v.reorder.is_empty() {
                    v.gop_id += 1;
                }
                if let Ok(Some(frame)) = v.decoder.decode(&v.annex_buf) {
                    let poc = v.decoder.last_poc();
                    v.reorder.insert((v.gop_id, poc), frame);
                    let mono = v
                        .pts_queue
                        .back()
                        .copied()
                        .map(|prev| pts_ms.max(prev + 1))
                        .unwrap_or(pts_ms);
                    v.pts_queue.push_back(mono);
                    return true;
                }
            }
            Ok(None) => {
                v.eof = true;
                if let Some(frame) = v.decoder.flush() {
                    let poc = v.decoder.last_poc();
                    v.reorder.insert((v.gop_id, poc), frame);
                    let next = v.pts_queue.back().copied().unwrap_or(v.last_pts_ms) + 33;
                    v.pts_queue.push_back(next);
                    return true;
                }
                return false;
            }
            Err(_) => {
                v.eof = true;
                return false;
            }
        }
    }
}

fn pop_cpu_frame(v: &mut ActiveCpuVideo) -> Option<(u64, YuvFrame)> {
    let key = *v.reorder.keys().next()?;
    let frame = v.reorder.remove(&key)?;
    let pts = v.pts_queue.pop_front().unwrap_or(v.last_pts_ms);
    Some((pts, frame))
}

fn publish_cpu_frame(
    v: &mut ActiveCpuVideo,
    frame: YuvFrame,
    latest_frame: &Arc<Mutex<Option<SharedVideoFrame>>>,
) {
    if frame.width == 0 || frame.height == 0 {
        v.decoder.recycle_frame(frame);
        return;
    }
    let image = yuv420_to_color_image(&frame);
    v.decoder.recycle_frame(frame);
    v.frame_seq += 1;
    *latest_frame.lock() = Some(SharedVideoFrame {
        image: Arc::new(image),
        frame_seq: v.frame_seq,
    });
}

fn parse_avcc_to_annex_b(avcc: &[u8]) -> Option<(usize, Vec<u8>)> {
    if avcc.len() < 7 || avcc[0] != 1 {
        return None;
    }
    let nal_len_size = ((avcc[4] & 0x03) as usize) + 1;
    let mut out = Vec::with_capacity(avcc.len() + 16);
    let mut pos = 5usize;
    let num_sps = (avcc[pos] & 0x1F) as usize;
    pos += 1;
    for _ in 0..num_sps {
        if pos + 2 > avcc.len() { return None; }
        let len = u16::from_be_bytes([avcc[pos], avcc[pos + 1]]) as usize;
        pos += 2;
        if pos + len > avcc.len() { return None; }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&avcc[pos..pos + len]);
        pos += len;
    }
    if pos >= avcc.len() { return Some((nal_len_size, out)); }
    let num_pps = avcc[pos] as usize;
    pos += 1;
    for _ in 0..num_pps {
        if pos + 2 > avcc.len() { return None; }
        let len = u16::from_be_bytes([avcc[pos], avcc[pos + 1]]) as usize;
        pos += 2;
        if pos + len > avcc.len() { return None; }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&avcc[pos..pos + len]);
        pos += len;
    }
    Some((nal_len_size, out))
}

fn avcc_packet_to_annex_b(pkt: &[u8], nal_len_size: usize, out: &mut Vec<u8>) -> bool {
    out.clear();
    let mut pos = 0usize;
    let mut has_idr = false;
    while pos + nal_len_size <= pkt.len() {
        let len = match nal_len_size {
            4 => u32::from_be_bytes([pkt[pos], pkt[pos + 1], pkt[pos + 2], pkt[pos + 3]]) as usize,
            2 => u16::from_be_bytes([pkt[pos], pkt[pos + 1]]) as usize,
            1 => pkt[pos] as usize,
            3 => ((pkt[pos] as usize) << 16) | ((pkt[pos + 1] as usize) << 8) | pkt[pos + 2] as usize,
            _ => return false,
        };
        pos += nal_len_size;
        if len == 0 || pos + len > pkt.len() { break; }
        if (pkt[pos] & 0x1F) == 5 { has_idr = true; }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&pkt[pos..pos + len]);
        pos += len;
    }
    has_idr
}

fn yuv420_to_color_image(frame: &YuvFrame) -> ColorImage {
    let w = frame.width;
    let h = frame.height;
    let cw = w / 2;
    let mut pixels = vec![Color32::BLACK; w * h];
    if frame.y.len() < w * h || frame.u.len() < cw * (h / 2) || frame.v.len() < cw * (h / 2) {
        return ColorImage { size: [w, h], pixels };
    }
    for cy in 0..(h / 2) {
        let y0 = (cy * 2) * w;
        let y1 = y0 + w;
        let cr = cy * cw;
        for cx in 0..(w / 2) {
            let u = frame.u[cr + cx] as i32 - 128;
            let v = frame.v[cr + cx] as i32 - 128;
            let rv = 459 * v + 128;
            let guv = -55 * u - 136 * v + 128;
            let bu = 541 * u + 128;
            for &p in &[y0 + cx * 2, y0 + cx * 2 + 1, y1 + cx * 2, y1 + cx * 2 + 1] {
                let c = 298 * (frame.y[p] as i32 - 16);
                pixels[p] = Color32::from_rgb(
                    ((c + rv) >> 8).clamp(0, 255) as u8,
                    ((c + guv) >> 8).clamp(0, 255) as u8,
                    ((c + bu) >> 8).clamp(0, 255) as u8,
                );
            }
        }
    }
    ColorImage { size: [w, h], pixels }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AudioQuality, CodecPreference, DecodeMode, VideoQuality, VideoStreamBundle};

    #[test]
    fn pip_auto_resolution_scales_cleanly_by_window_to_display_ratio() {
        assert_eq!(VideoStreamBundle::compute_auto_target_height(200, 1440, true, true, true), 360);
        assert_eq!(VideoStreamBundle::compute_auto_target_height(360, 1440, true, true, false), 480);
        assert_eq!(VideoStreamBundle::compute_auto_target_height(540, 1440, true, true, false), 720);
        assert_eq!(VideoStreamBundle::compute_auto_target_height(800, 1440, true, true, false), 1080);
        assert_eq!(VideoStreamBundle::compute_auto_target_height(2160, 2160, false, true, false), 2160);
    }

    #[test]
    #[ignore]
    fn live_verify_youtube_api_4k_av1_vsr_hdr_and_gaming_igpu() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let hw = HardwareProfile::detect();
        println!("HW: {}", hw.summary_line());

        let yt = crate::youtube::YouTubeClient::new();

        // 1. Live YouTube Home Feed + Search + Watch Page + Comments
        let home = rt.block_on(yt.get_home_feed()).expect("get_home_feed");
        println!("HOME: {} videos, {} chips, {} shorts", home.videos.len(), home.chips.len(), home.shorts.len());
        assert!(!home.videos.is_empty(), "Home feed should return videos");

        let search = rt
            .block_on(yt.search("4k hdr nature", crate::model::SearchFilter::Uhd4k))
            .expect("search");
        println!("SEARCH 4K: {} videos", search.videos.len());
        assert!(!search.videos.is_empty());

        let watch = rt
            .block_on(yt.get_watch_page("dQw4w9WgXcQ", None))
            .expect("get_watch_page");
        println!(
            "WATCH: '{}' by '{}' ({} related, {} comments)",
            watch.video.title,
            watch.video.channel_name,
            watch.related_videos.len(),
            watch.comments.len()
        );
        assert!(!watch.related_videos.is_empty());

        // 2. Live 4K/HDR/AV1/VP9/1080p Premium stream resolution (`LXb3EKWsInQ` Costa Rica 4K60 HDR!)
        let (_audio, bundle) = rt
            .block_on(yt.resolve_media_streams("LXb3EKWsInQ", AudioQuality::High))
            .expect("resolve 4K60 HDR streams");
        println!(
            "STREAMS ({}): {:?}",
            bundle.streams.len(),
            bundle
                .available_qualities()
                .iter()
                .map(|(_, l)| l.clone())
                .collect::<Vec<_>>()
        );
        assert!(bundle.streams.iter().any(|s| s.height >= 2160), "Expected 4K 2160p stream!");
        assert!(bundle.has_av1(), "Expected AV1 stream!");

        // 3. Benchmark RTX NVIDIA VSR (720p -> 1440p upscale + RTX HDR) AND Gaming Intel iGPU (4K -> 480p PiP + CAS!)
        #[cfg(windows)]
        for (label, is_gaming, upscale, req_q, tw, th) in [
            ("RTX VSR 720p->1440p + RTX HDR", false, UpscaleMode::NvidiaVsr, VideoQuality::Hd720p, 2560, 1440),
            ("RTX 4K60 HDR -> 1080p", false, UpscaleMode::NvidiaVsr, VideoQuality::Uhd2160p, 1920, 1080),
            ("GAMING iGPU 1080p->480p PiP + CAS", true, UpscaleMode::FidelityFxCas, VideoQuality::Fhd1080p, 480, 270),
        ] {
            let plan = hw.select_decode_plan(
                DecodeMode::AutoGamingAware,
                upscale,
                HdrMode::Auto,
                true,
                is_gaming,
            );
            let candidates = bundle.ordered_candidates(
                req_q,
                req_q.target_height(),
                true,
                CodecPreference::AutoEfficient,
                plan.av1_hw_supported,
            );
            let cancel = Arc::new(AtomicBool::new(false));
            let gen = Arc::new(AtomicU64::new(1));
            let gp = crate::video_gpu::GpuFrameParams {
                target_w: tw,
                target_h: th,
                upscale: plan.effective_upscale,
                vsr_strength: 2,
                cas_sharpness: 0.55,
                hdr_mode: plan.effective_hdr,
            };
            let (mut backend, stats) = open_best_online_backend(
                1,
                &candidates,
                &plan,
                yt.http_client(),
                rt.handle(),
                cancel,
                0,
                gp,
                None,
                &gen,
            )
            .expect("open GPU backend");

            let t0 = Instant::now();
            let mut frames = 0usize;
            if let ActiveBackend::Gpu {
                ref mut decoder,
                ref mut queued_frame,
                ..
            } = backend
            {
                if queued_frame.take().is_some() {
                    frames += 1;
                }
                let gp2 = crate::video_gpu::GpuFrameParams {
                    target_w: tw,
                    target_h: th,
                    upscale: plan.effective_upscale,
                    vsr_strength: 2,
                    cas_sharpness: 0.55,
                    hdr_mode: plan.effective_hdr,
                };
                while frames < 60 {
                    if decoder.read_next_frame(&gp2, 0).expect("frame").is_none() {
                        break;
                    }
                    frames += 1;
                }
            }
            let elapsed = t0.elapsed();
            println!(
                "BENCH [{label}]: {}x{} {} -> {}x{} on {} (VSR={}, RTX_HDR={}) = {:.1} fps",
                stats.src_width,
                stats.src_height,
                stats.codec,
                stats.out_width,
                stats.out_height,
                stats.adapter_name,
                stats.vsr_hardware_active,
                stats.rtx_hdr_active,
                frames as f64 / elapsed.as_secs_f64()
            );
            assert!(frames >= 30);
        }
    }
}
