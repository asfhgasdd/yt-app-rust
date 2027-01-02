//! Adapter-aware Direct3D 11 + Media Foundation GPU hardware video decoder.
//!
//! - Creates `ID3D11Device` on the **exact DXGI adapter chosen by `HardwareProfile`**
//!   (Intel/AMD iGPU while gaming, NVIDIA RTX dGPU for VSR/RTX HDR when not gaming!).
//! - Decodes **AV1, VP9, and H.264 up to 8K/4K60 & 10-bit HDR10 (`P010`)** on GPU DXVA.
//! - Routes decoded `ID3D11Texture2D` directly into `GpuVideoProcessor` for hardware
//!   **NVIDIA VSR / Intel VSR / RTX Video HDR / FidelityFX CAS / Lanczos3 / HDR10 ACES**
//!   and GPU scaling to exact viewport/PiP dimensions before CPU readback!
//! - Releases all GPU & Media Foundation resources immediately on drop -> **0 MB VRAM when idle**.

#![cfg(windows)]

use crate::audio::stream_source::HttpRangeMediaSource;
use crate::hardware::GpuVendor;
use crate::model::{HdrMode, ResolvedVideoStream, UpscaleMode, VideoCodec};
use crate::video_upscale::GpuVideoProcessor;
use egui::{Color32, ColorImage};
use parking_lot::Mutex;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Once};
use symphonia::core::io::MediaSource;
use windows::core::{implement, Error, Interface, Result as WinResult, GUID, HSTRING, PROPVARIANT};
use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, S_FALSE, S_OK};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory1};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFSourceReader, MFCreateAttributes, MFCreateDXGIDeviceManager, MFCreateMFByteStreamOnStream,
    MFCreateMediaType, MFCreateSourceReaderFromByteStream, MFCreateSourceReaderFromURL,
    MFMediaType_Video, MFStartup, MFVideoFormat_NV12, MFVideoFormat_P010, MFVideoFormat_RGB32,
    MF_BYTESTREAM_CONTENT_TYPE, MF_BYTESTREAM_ORIGIN_NAME, MF_LOW_LATENCY, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_D3D_MANAGER,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION,
    MFSTARTUP_NOSOCKET,
};
use windows::Win32::System::Com::{
    CoInitializeEx, ISequentialStream_Impl, IStream, IStream_Impl, COINIT_MULTITHREADED, LOCKTYPE,
    STATFLAG, STATSTG, STGC, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};

static MF_INIT: Once = Once::new();

/// Pre-warm COM + Media Foundation DLLs + HLSL compute shader bytecode on a background
/// thread at app launch (0 MB VRAM) so the very first video click opens in <1s.
pub fn prewarm_mf_runtime() {
    ensure_mf_started();
    crate::video_upscale::precompile_post_process_shader();
}

fn ensure_mf_started() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    MF_INIT.call_once(|| unsafe {
        let _ = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
    });
}

#[implement(IStream)]
struct HttpRangeComStream {
    inner: Mutex<HttpRangeMediaSource>,
    total_len: u64,
}

impl ISequentialStream_Impl for HttpRangeComStream_Impl {
    fn Read(&self, pv: *mut core::ffi::c_void, cb: u32, pcbread: *mut u32) -> windows::core::HRESULT {
        if pv.is_null() {
            return E_POINTER;
        }
        let buf = unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, cb as usize) };
        let mut guard = self.inner.lock();
        let mut total = 0usize;
        while total < buf.len() {
            match guard.read(&mut buf[total..]) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(_) => break,
            }
        }
        if !pcbread.is_null() {
            unsafe {
                *pcbread = total as u32;
            }
        }
        if total < buf.len() { S_FALSE } else { S_OK }
    }

    fn Write(&self, _pv: *const core::ffi::c_void, _cb: u32, _pcbwritten: *mut u32) -> windows::core::HRESULT {
        E_NOTIMPL
    }
}

impl IStream_Impl for HttpRangeComStream_Impl {
    fn Seek(
        &self,
        dlibmove: i64,
        dworigin: STREAM_SEEK,
        plibnewposition: *mut u64,
    ) -> WinResult<()> {
        let pos = match dworigin {
            STREAM_SEEK_SET => SeekFrom::Start(dlibmove.max(0) as u64),
            STREAM_SEEK_CUR => SeekFrom::Current(dlibmove),
            STREAM_SEEK_END => SeekFrom::End(dlibmove),
            _ => SeekFrom::Start(dlibmove.max(0) as u64),
        };
        let mut guard = self.inner.lock();
        let new_pos = guard.seek(pos).map_err(|_| Error::from(E_NOTIMPL))?;
        if !plibnewposition.is_null() {
            unsafe {
                *plibnewposition = new_pos;
            }
        }
        Ok(())
    }

    fn SetSize(&self, _libnewsize: u64) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn CopyTo(&self, _pstm: Option<&IStream>, _cb: u64, _pcbread: *mut u64, _pcbwritten: *mut u64) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn Commit(&self, _grfcommitflags: &STGC) -> WinResult<()> {
        Ok(())
    }

    fn Revert(&self) -> WinResult<()> {
        Ok(())
    }

    fn LockRegion(&self, _liboffset: u64, _cb: u64, _dwlocktype: &LOCKTYPE) -> WinResult<()> {
        Ok(())
    }

    fn UnlockRegion(&self, _liboffset: u64, _cb: u64, _dwlocktype: u32) -> WinResult<()> {
        Ok(())
    }

    fn Stat(&self, pstatstg: *mut STATSTG, _grfstatflag: &STATFLAG) -> WinResult<()> {
        if pstatstg.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            *pstatstg = STATSTG::default();
            (*pstatstg).cbSize = self.total_len;
        }
        Ok(())
    }

    fn Clone(&self) -> WinResult<IStream> {
        Err(Error::from(E_NOTIMPL))
    }
}

pub struct GpuDecodedFrame {
    pub pts_ms: u64,
    pub image: ColorImage,
    pub vsr_active: bool,
    pub rtx_hdr_active: bool,
    pub upscaler_name: &'static str,
}

pub struct GpuFrameParams {
    pub target_w: u32,
    pub target_h: u32,
    pub upscale: UpscaleMode,
    pub vsr_strength: u8,
    pub cas_sharpness: f32,
    pub hdr_mode: HdrMode,
}

pub struct ReusableGpuCtx {
    d3d_device: ID3D11Device,
    d3d_ctx: ID3D11DeviceContext,
    dxgi_mgr: IMFDXGIDeviceManager,
    vproc: GpuVideoProcessor,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    row_scratch: Vec<u32>,
    adapter_index: Option<u32>,
    vendor: GpuVendor,
}

pub struct MfGpuDecoder {
    d3d_device: ID3D11Device,
    d3d_ctx: ID3D11DeviceContext,
    dxgi_mgr: IMFDXGIDeviceManager,
    reader: IMFSourceReader,
    vproc: GpuVideoProcessor,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    row_scratch: Vec<u32>,
    adapter_index: Option<u32>,
    vendor: GpuVendor,
    buffered_frac_bits: Option<Arc<AtomicU32>>,
    output_is_nv12_or_p010: bool,
    pub is_hdr_stream: bool,
    pub width: u32,
    pub height: u32,
    pub eof: bool,
}

impl MfGpuDecoder {
    pub fn buffered_fraction(&self) -> f32 {
        self.buffered_frac_bits
            .as_ref()
            .map(|a| f32::from_bits(a.load(Ordering::Relaxed)).clamp(0.0, 1.0))
            .unwrap_or(1.0)
    }

    /// Extract the warm D3D11 device, DXGI manager, VideoProcessor, and staging buffers
    /// when switching directly to another video/Short (0 ms GPU re-init, while Stop still
    /// drops everything to keep idle VRAM at 0 MB!).
    pub fn into_reusable(self) -> ReusableGpuCtx {
        ReusableGpuCtx {
            d3d_device: self.d3d_device,
            d3d_ctx: self.d3d_ctx,
            dxgi_mgr: self.dxgi_mgr,
            vproc: self.vproc,
            staging: self.staging,
            row_scratch: self.row_scratch,
            adapter_index: self.adapter_index,
            vendor: self.vendor,
        }
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn open_stream(
        stream: &ResolvedVideoStream,
        http: &reqwest::Client,
        rt: &tokio::runtime::Handle,
        cancel: Arc<AtomicBool>,
        adapter_index: Option<u32>,
        vendor: GpuVendor,
        start_pos_ms: u64,
    ) -> Result<Self, String> {
        Self::open_stream_with_ctx(
            stream,
            http,
            rt,
            cancel,
            adapter_index,
            vendor,
            start_pos_ms,
            None,
        )
        .map_err(|(e, _)| e)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_stream_with_ctx(
        stream: &ResolvedVideoStream,
        http: &reqwest::Client,
        rt: &tokio::runtime::Handle,
        cancel: Arc<AtomicBool>,
        adapter_index: Option<u32>,
        vendor: GpuVendor,
        start_pos_ms: u64,
        mut reusable: Option<ReusableGpuCtx>,
    ) -> Result<Self, (String, Option<ReusableGpuCtx>)> {
        ensure_mf_started();
        static AV1_MF_UNSUPPORTED: AtomicBool = AtomicBool::new(false);
        static H264_MF_UNSUPPORTED: AtomicBool = AtomicBool::new(false);
        if stream.codec == VideoCodec::Av1 && AV1_MF_UNSUPPORTED.load(Ordering::Relaxed) {
            return Err(("AV1 Media Foundation decoder unsupported on this system".to_string(), reusable));
        }
        if stream.codec == VideoCodec::H264 && H264_MF_UNSUPPORTED.load(Ordering::Relaxed) {
            return Err(("H.264 fragmented MP4 Media Foundation stream unsupported on this system".to_string(), reusable));
        }
        // Overlap HTTP chunk-0 download with D3D11/DXGI device creation (or reuse existing GPU context in 0ms!)
        let pending_src = HttpRangeMediaSource::begin_open_for_video(
            http.clone(),
            rt.clone(),
            stream.url.clone(),
            stream.user_agent.clone(),
            stream.content_length,
            cancel,
        );

        let (content_type, origin_name) = match stream.codec {
            VideoCodec::Vp9 => ("video/webm", "video.webm"),
            VideoCodec::H264 | VideoCodec::Av1 => ("video/mp4", "video.mp4"),
        };

        unsafe {
            let matching_ctx = reusable
                .take()
                .filter(|c| c.adapter_index == adapter_index && c.vendor == vendor);
            let ctx = match matching_ctx {
                Some(c) => c,
                None => {
                    let (d3d_device, d3d_ctx, dxgi_mgr) = match create_adapter_d3d11(adapter_index) {
                        Ok(t) => t,
                        Err(e) => return Err((e, None)),
                    };
                    let vproc = GpuVideoProcessor::new(d3d_device.clone(), d3d_ctx.clone(), vendor);
                    ReusableGpuCtx {
                        d3d_device,
                        d3d_ctx,
                        dxgi_mgr,
                        vproc,
                        staging: None,
                        row_scratch: Vec::new(),
                        adapter_index,
                        vendor,
                    }
                }
            };

            let range_src = match pending_src.finish_open() {
                Ok(s) => s,
                Err(e) => return Err((e, Some(ctx))),
            };
            let buffered_frac_bits = Some(range_src.buffered_fraction_handle());
            let total_len = range_src
                .byte_len()
                .unwrap_or(stream.content_length.unwrap_or(0));

            let com_stream: IStream = HttpRangeComStream {
                inner: Mutex::new(range_src),
                total_len,
            }
            .into();
            let byte_stream = match MFCreateMFByteStreamOnStream(&com_stream) {
                Ok(bs) => bs,
                Err(e) => return Err((format!("MFCreateMFByteStreamOnStream failed: {e}"), Some(ctx))),
            };
            if let Ok(bs_attrs) = byte_stream.cast::<IMFAttributes>() {
                let _ = bs_attrs.SetString(&MF_BYTESTREAM_CONTENT_TYPE, &HSTRING::from(content_type));
                let _ = bs_attrs.SetString(&MF_BYTESTREAM_ORIGIN_NAME, &HSTRING::from(origin_name));
            }

            // Use pure DXVA hardware decode (enable_adv_vp = false) FIRST — avoids instantiating
            // Media Foundation's slow internal VideoProcessor MFT since our own GpuVideoProcessor
            // handles NV12/P010 -> BGRA, VSR, CAS, and HDR10 on GPU!
            let attrs = match create_reader_attrs(&ctx.dxgi_mgr, false) {
                Ok(a) => a,
                Err(e) => return Err((e, Some(ctx))),
            };

            let reader = match MFCreateSourceReaderFromByteStream(&byte_stream, &attrs) {
                Ok(r) => r,
                Err(first_err) => {
                    // Never waste another multi-second stream scan retrying AV1 or E_UNEXPECTED (0x8000FFFF)!
                    let is_catastrophic = first_err.code().0 == 0x8000FFFF_u32 as i32;
                    if stream.codec == VideoCodec::Av1 {
                        AV1_MF_UNSUPPORTED.store(true, Ordering::Relaxed);
                        return Err((format!("MFCreateSourceReaderFromByteStream failed: {first_err}"), Some(ctx)));
                    }
                    if is_catastrophic {
                        if stream.codec == VideoCodec::H264 {
                            H264_MF_UNSUPPORTED.store(true, Ordering::Relaxed);
                        }
                        return Err((format!("MFCreateSourceReaderFromByteStream failed: {first_err}"), Some(ctx)));
                    }
                    let adv_attrs = match create_reader_attrs(&ctx.dxgi_mgr, true) {
                        Ok(a) => a,
                        Err(e) => return Err((e, Some(ctx))),
                    };
                    match MFCreateSourceReaderFromByteStream(&byte_stream, &adv_attrs) {
                        Ok(r) => r,
                        Err(e) => return Err((format!("MFCreateSourceReaderFromByteStream failed: {e}"), Some(ctx))),
                    }
                }
            };

            Self::finish_open_with_ctx(
                ctx,
                reader,
                stream.width,
                stream.height,
                stream.is_hdr,
                start_pos_ms,
                buffered_frac_bits,
            )
        }
    }

    pub fn open_local_file(
        path: &Path,
        adapter_index: Option<u32>,
        vendor: GpuVendor,
        start_pos_ms: u64,
    ) -> Result<Self, String> {
        ensure_mf_started();
        unsafe {
            let (d3d_device, d3d_ctx, dxgi_mgr) = create_adapter_d3d11(adapter_index)?;
            let attrs = create_reader_attrs(&dxgi_mgr, true)?;
            let hpath = HSTRING::from(path.to_string_lossy().as_ref());
            let reader = MFCreateSourceReaderFromURL(&hpath, &attrs)
                .map_err(|e| format!("MFCreateSourceReaderFromURL(file) failed: {e}"))?;
            let vproc = GpuVideoProcessor::new(d3d_device.clone(), d3d_ctx.clone(), vendor);
            let ctx = ReusableGpuCtx {
                d3d_device,
                d3d_ctx,
                dxgi_mgr,
                vproc,
                staging: None,
                row_scratch: Vec::new(),
                adapter_index,
                vendor,
            };
            Self::finish_open_with_ctx(ctx, reader, 1920, 1080, false, start_pos_ms, None)
                .map_err(|(e, _)| e)
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn finish_open_with_ctx(
        ctx: ReusableGpuCtx,
        reader: IMFSourceReader,
        fallback_w: u32,
        fallback_h: u32,
        is_hdr_stream: bool,
        start_pos_ms: u64,
        buffered_frac_bits: Option<Arc<AtomicU32>>,
    ) -> Result<Self, (String, Option<ReusableGpuCtx>)> {
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        if let Err(e) = reader.SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true) {
            return Err((format!("SetStreamSelection(video) failed: {e}"), Some(ctx)));
        }

        // Prefer native GPU DXVA formats (P010 for 10-bit HDR10, NV12 for 8-bit SDR) so our
        // D3D11 VideoProcessor handles NVIDIA VSR / Intel VSR / RTX HDR / FidelityFX CAS in hardware!
        let mut output_is_nv12_or_p010 = false;
        let preferred_subtypes: &[GUID] = if is_hdr_stream {
            &[MFVideoFormat_P010, MFVideoFormat_NV12, MFVideoFormat_RGB32]
        } else {
            &[MFVideoFormat_NV12, MFVideoFormat_RGB32]
        };

        let mut negotiated = false;
        for &subtype in preferred_subtypes {
            let Ok(mt) = MFCreateMediaType() else { continue };
            let _ = mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
            let _ = mt.SetGUID(&MF_MT_SUBTYPE, &subtype);
            if reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &mt)
                .is_ok()
            {
                output_is_nv12_or_p010 = subtype != MFVideoFormat_RGB32;
                negotiated = true;
                break;
            }
        }
        if !negotiated {
            return Err(("Could not negotiate GPU NV12/P010/RGB32 output media type".to_string(), Some(ctx)));
        }

        let (width, height) = read_frame_size(&reader).unwrap_or((fallback_w, fallback_h));

        let mut dec = Self {
            d3d_device: ctx.d3d_device,
            d3d_ctx: ctx.d3d_ctx,
            dxgi_mgr: ctx.dxgi_mgr,
            reader,
            vproc: ctx.vproc,
            staging: ctx.staging,
            row_scratch: ctx.row_scratch,
            adapter_index: ctx.adapter_index,
            vendor: ctx.vendor,
            buffered_frac_bits,
            output_is_nv12_or_p010,
            is_hdr_stream,
            width,
            height,
            eof: false,
        };

        if start_pos_ms > 500 {
            let _ = dec.seek(start_pos_ms);
        }
        Ok(dec)
    }

    pub fn seek(&mut self, target_ms: u64) -> bool {
        unsafe {
            // Only Flush when recovering from EOS (e.g. Shorts loop); calling Flush before
            // SetCurrentPosition mid-stream causes WebM/VP9 SourceReader to throw MF_E_UNEXPECTED (0xC00D36BB)!
            if self.eof {
                let _ = self.reader.Flush(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32);
            }
            let prop = PROPVARIANT::from((target_ms as i64).saturating_mul(10_000));
            let ok = self
                .reader
                .SetCurrentPosition(&GUID::zeroed(), &prop)
                .is_ok();
            if ok {
                self.eof = false;
            }
            ok
        }
    }

    pub fn read_next_frame(
        &mut self,
        params: &GpuFrameParams,
        skip_before_pts_ms: u64,
    ) -> Result<Option<GpuDecodedFrame>, String> {
        if self.eof {
            return Ok(None);
        }
        let mut skipped_frames = 0u32;
        unsafe {
            loop {
                let mut flags = 0u32;
                let mut timestamp_100ns = 0i64;
                let mut sample = None;

                self.reader
                    .ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut timestamp_100ns),
                        Some(&mut sample),
                    )
                    .map_err(|e| format!("MF ReadSample failed: {e}"))?;

                if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
                    if let Some((w, h)) = read_frame_size(&self.reader) {
                        self.width = w;
                        self.height = h;
                    }
                }
                if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    self.eof = true;
                    return Ok(None);
                }

                let Some(sample) = sample else {
                    continue;
                };
                let pts_ms = (timestamp_100ns.max(0) as u64) / 10_000;

                // FAST DXVA IN-VRAM KEYFRAME CATCH-UP:
                // When seeking into the middle of a ~5s DASH GOP (or catching up after a stall),
                // drop intermediate frames BEFORE GPU VideoProcessor + D3D11 staging Copy/Map +
                // CPU readback so hardware DXVA burns through the GOP at 500–1000+ FPS with
                // zero CPU-GPU stalls and zero FPS lag!
                if skip_before_pts_ms > 0 && pts_ms + 35 < skip_before_pts_ms && skipped_frames < 360 {
                    skipped_frames += 1;
                    continue;
                }

                let buffer = sample
                    .GetBufferByIndex(0)
                    .or_else(|_| sample.ConvertToContiguousBuffer())
                    .map_err(|e| format!("MF GetBuffer failed: {e}"))?;

                // Compute clean aspect-locked GPU output dimensions (upscales for VSR/CAS or downscales for PiP!)
                let (dst_w, dst_h) = compute_gpu_output_size(
                    self.width,
                    self.height,
                    params.target_w,
                    params.target_h,
                    params.upscale.is_enabled(),
                );

                let image = if let Ok(dxgi_buf) = buffer.cast::<IMFDXGIBuffer>() {
                    self.process_and_readback_dxgi(&dxgi_buf, dst_w, dst_h, params)?
                } else if !self.output_is_nv12_or_p010 {
                    if let Ok(buf2d) = buffer.cast::<IMF2DBuffer>() {
                        read_2d_bgra(&buf2d, self.width as usize, self.height as usize, &mut self.row_scratch)?
                    } else {
                        read_linear_bgra(&buffer, self.width as usize, self.height as usize, &mut self.row_scratch)?
                    }
                } else {
                    read_cpu_nv12(&buffer, self.width as usize, self.height as usize)?
                };

                return Ok(Some(GpuDecodedFrame {
                    pts_ms,
                    image,
                    vsr_active: self.vproc.active_vsr_applied,
                    rtx_hdr_active: self.vproc.active_rtx_hdr_applied,
                    upscaler_name: self.vproc.active_upscaler_name,
                }));
            }
        }
    }

    unsafe fn process_and_readback_dxgi(
        &mut self,
        dxgi_buf: &IMFDXGIBuffer,
        dst_w: u32,
        dst_h: u32,
        params: &GpuFrameParams,
    ) -> Result<ColorImage, String> {
        let mut tex_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        dxgi_buf
            .GetResource(&ID3D11Texture2D::IID, &mut tex_ptr)
            .map_err(|e| format!("IMFDXGIBuffer::GetResource failed: {e}"))?;
        let src_tex: ID3D11Texture2D = ID3D11Texture2D::from_raw(tex_ptr);
        let subresource = dxgi_buf.GetSubresourceIndex().unwrap_or(0);

        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        src_tex.GetDesc(&mut src_desc);
        let src_w = self.width.min(src_desc.Width).max(1);
        let src_h = self.height.min(src_desc.Height).max(1);

        // Run GPU VideoProcessor (NV12/P010 -> BGRA + NVIDIA/Intel VSR + RTX HDR + FidelityFX CAS / Lanczos3 / ACES HDR10!)
        let (final_tex, final_sub, read_w, read_h) = match self.vproc.process_texture(
            &src_tex,
            subresource,
            src_w,
            src_h,
            dst_w,
            dst_h,
            self.is_hdr_stream,
            params.upscale,
            params.vsr_strength,
            params.cas_sharpness,
            params.hdr_mode,
        ) {
            Ok(processed) => (processed, 0u32, dst_w, dst_h),
            Err(_) if !self.output_is_nv12_or_p010 => (src_tex, subresource, src_w, src_h),
            Err(e) => return Err(e),
        };

        let mut fdesc = D3D11_TEXTURE2D_DESC::default();
        final_tex.GetDesc(&mut fdesc);
        let need_new = match self.staging {
            Some((_, sw, sh)) => sw != fdesc.Width || sh != fdesc.Height,
            None => true,
        };
        if need_new {
            let mut sdesc = fdesc;
            sdesc.MipLevels = 1;
            sdesc.ArraySize = 1;
            sdesc.Usage = D3D11_USAGE_STAGING;
            sdesc.BindFlags = 0;
            sdesc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            sdesc.MiscFlags = 0;
            let mut stex: Option<ID3D11Texture2D> = None;
            self.d3d_device
                .CreateTexture2D(&sdesc, None, Some(&mut stex))
                .map_err(|e| format!("CreateTexture2D(staging) failed: {e}"))?;
            self.staging = stex.map(|t| (t, fdesc.Width, fdesc.Height));
        }

        let (ref staging_tex, _, _) = self.staging.as_ref().unwrap();
        self.d3d_ctx
            .CopySubresourceRegion(staging_tex, 0, 0, 0, 0, &final_tex, final_sub, None);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        self.d3d_ctx
            .Map(staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| format!("D3D11 Map(staging) failed: {e}"))?;

        let img = bgra_to_color_image(
            mapped.pData as *const u8,
            mapped.RowPitch as isize,
            read_w.min(fdesc.Width) as usize,
            read_h.min(fdesc.Height) as usize,
            &mut self.row_scratch,
        );
        self.d3d_ctx.Unmap(staging_tex, 0);
        Ok(img)
    }
}

unsafe fn create_adapter_d3d11(
    adapter_index: Option<u32>,
) -> Result<(ID3D11Device, ID3D11DeviceContext, IMFDXGIDeviceManager), String> {
    let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut d3d_device: Option<ID3D11Device> = None;
    let mut d3d_ctx: Option<ID3D11DeviceContext> = None;

    let adapter_opt: Option<IDXGIAdapter> = adapter_index.and_then(|idx| {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let a1 = factory.EnumAdapters1(idx).ok()?;
        a1.cast::<IDXGIAdapter>().ok()
    });

    if let Some(ref adapter) = adapter_opt {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            None,
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&mut d3d_device),
            None,
            Some(&mut d3d_ctx),
        )
        .map_err(|e| format!("D3D11CreateDevice(adapter) failed: {e}"))?;
    } else {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&mut d3d_device),
            None,
            Some(&mut d3d_ctx),
        )
        .map_err(|e| format!("D3D11CreateDevice(default) failed: {e}"))?;
    }

    let d3d_device = d3d_device.ok_or_else(|| "D3D11 device null".to_string())?;
    let d3d_ctx = d3d_ctx.ok_or_else(|| "D3D11 context null".to_string())?;
    if let Ok(mt) = d3d_device.cast::<ID3D10Multithread>() {
        let _ = mt.SetMultithreadProtected(true);
    }

    let mut reset_token = 0u32;
    let mut dxgi_mgr: Option<IMFDXGIDeviceManager> = None;
    MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_mgr)
        .map_err(|e| format!("MFCreateDXGIDeviceManager failed: {e}"))?;
    let dxgi_mgr = dxgi_mgr.ok_or_else(|| "DXGI manager null".to_string())?;
    dxgi_mgr
        .ResetDevice(&d3d_device, reset_token)
        .map_err(|e| format!("DXGI ResetDevice failed: {e}"))?;

    Ok((d3d_device, d3d_ctx, dxgi_mgr))
}

unsafe fn create_reader_attrs(
    dxgi_mgr: &IMFDXGIDeviceManager,
    enable_adv_vp: bool,
) -> Result<IMFAttributes, String> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 4).map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
    let attrs = attrs.ok_or_else(|| "MF attributes null".to_string())?;
    let _ = attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, dxgi_mgr);
    let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
    if enable_adv_vp {
        let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1);
    }
    let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
    Ok(attrs)
}

unsafe fn read_frame_size(reader: &IMFSourceReader) -> Option<(u32, u32)> {
    let mt = reader
        .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
        .ok()?;
    let packed = mt.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
    let w = (packed >> 32) as u32;
    let h = (packed & 0xFFFF_FFFF) as u32;
    if w > 0 && h > 0 { Some((w, h)) } else { None }
}

/// Compute aspect-locked GPU VideoProcessor output size:
/// - In small PiP or windowed mode: GPU downscales 4K/1440p -> exact display pixel size (ultra-fast readback!)
/// - When Upscaling (NVIDIA VSR / Intel VSR / CAS) is ON and viewport > source: GPU upscales up to target!
fn compute_gpu_output_size(
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
    upscaling_enabled: bool,
) -> (u32, u32) {
    let src_w = src_w.max(64);
    let src_h = src_h.max(36);
    let max_w = target_w.clamp(240, 3840);
    let max_h = target_h.clamp(135, 2160);

    let (cap_w, cap_h) = if upscaling_enabled {
        (max_w, max_h)
    } else {
        (max_w.min(src_w), max_h.min(src_h))
    };

    let scale_w = cap_w as f32 / src_w as f32;
    let scale_h = cap_h as f32 / src_h as f32;
    let scale = scale_w.min(scale_h).clamp(0.1, 4.0);
    let out_w = ((src_w as f32 * scale).round() as u32).max(64) & !1;
    let out_h = ((src_h as f32 * scale).round() as u32).max(36) & !1;
    (out_w.max(64), out_h.max(36))
}

/// Single-pass AVX2 non-temporal streaming readback (`vmovntdqa`) directly from Uncached
/// Write-Combined GPU staging memory -> RGBA `Color32` framebuffer (32 pixels / 2 cache lines
/// per loop iteration, zero intermediate `row_scratch` copy!).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn stream_swizzle_wc_bgra_row_avx2(src: *const u32, dst: *mut u32, width: usize) {
    use std::arch::x86_64::*;
    let shuf = _mm256_setr_epi8(
        2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
        2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
    );
    let alpha = _mm256_set1_epi32(0xFF00_0000_u32 as i32);
    let mut x = 0usize;

    // Advance until `src.add(x)` is 32-byte aligned so `_mm256_stream_load_si256` (`vmovntdqa`) is legal
    while x < width && ((src.add(x) as usize) & 31) != 0 {
        let bgra = *src.add(x);
        let rb = ((bgra & 0x00FF_0000) >> 16) | ((bgra & 0x0000_00FF) << 16);
        *dst.add(x) = rb | (bgra & 0x0000_FF00) | 0xFF00_0000;
        x += 1;
    }

    // 4x unrolled streaming load: 32 pixels (128 bytes = 2 cache lines) per iteration directly from WC GPU RAM!
    while x + 32 <= width {
        let p = src.add(x) as *const __m256i;
        let v0 = _mm256_stream_load_si256(p);
        let v1 = _mm256_stream_load_si256(p.add(1));
        let v2 = _mm256_stream_load_si256(p.add(2));
        let v3 = _mm256_stream_load_si256(p.add(3));
        let r0 = _mm256_or_si256(_mm256_shuffle_epi8(v0, shuf), alpha);
        let r1 = _mm256_or_si256(_mm256_shuffle_epi8(v1, shuf), alpha);
        let r2 = _mm256_or_si256(_mm256_shuffle_epi8(v2, shuf), alpha);
        let r3 = _mm256_or_si256(_mm256_shuffle_epi8(v3, shuf), alpha);
        let d = dst.add(x) as *mut __m256i;
        _mm256_storeu_si256(d, r0);
        _mm256_storeu_si256(d.add(1), r1);
        _mm256_storeu_si256(d.add(2), r2);
        _mm256_storeu_si256(d.add(3), r3);
        x += 32;
    }

    while x + 8 <= width {
        let v = _mm256_stream_load_si256(src.add(x) as *const __m256i);
        let rgba = _mm256_or_si256(_mm256_shuffle_epi8(v, shuf), alpha);
        _mm256_storeu_si256(dst.add(x) as *mut __m256i, rgba);
        x += 8;
    }

    while x < width {
        let bgra = *src.add(x);
        let rb = ((bgra & 0x00FF_0000) >> 16) | ((bgra & 0x0000_00FF) << 16);
        *dst.add(x) = rb | (bgra & 0x0000_FF00) | 0xFF00_0000;
        x += 1;
    }
}

unsafe fn bgra_to_color_image(
    base: *const u8,
    pitch: isize,
    width: usize,
    height: usize,
    row_scratch: &mut Vec<u32>,
) -> ColorImage {
    #[cfg(target_arch = "x86_64")]
    let use_avx2 = std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    let use_avx2 = false;

    let mut pixels: Vec<Color32> = Vec::with_capacity(width * height);
    let dst_ptr = pixels.as_mut_ptr() as *mut u32;
    if use_avx2 {
        #[cfg(target_arch = "x86_64")]
        for y in 0..height {
            let src = base.offset(y as isize * pitch) as *const u32;
            let dst = dst_ptr.add(y * width);
            stream_swizzle_wc_bgra_row_avx2(src, dst, width);
        }
    } else {
        if row_scratch.len() < width {
            row_scratch.resize(width, 0);
        }
        for y in 0..height {
            let src = base.offset(y as isize * pitch) as *const u32;
            std::ptr::copy_nonoverlapping(src, row_scratch.as_mut_ptr(), width);
            let dst = dst_ptr.add(y * width);
            for x in 0..width {
                let bgra = *row_scratch.get_unchecked(x);
                let rb = ((bgra & 0x00FF_0000) >> 16) | ((bgra & 0x0000_00FF) << 16);
                let g = bgra & 0x0000_FF00;
                *dst.add(x) = rb | g | 0xFF00_0000;
            }
        }
    }
    pixels.set_len(width * height);
    ColorImage {
        size: [width, height],
        pixels,
    }
}

unsafe fn read_2d_bgra(
    buf2d: &IMF2DBuffer,
    width: usize,
    height: usize,
    scratch: &mut Vec<u32>,
) -> Result<ColorImage, String> {
    let mut scan0: *mut u8 = std::ptr::null_mut();
    let mut pitch: i32 = 0;
    buf2d
        .Lock2D(&mut scan0, &mut pitch)
        .map_err(|e| format!("Lock2D failed: {e}"))?;
    let img = bgra_to_color_image(scan0, pitch as isize, width, height, scratch);
    let _ = buf2d.Unlock2D();
    Ok(img)
}

unsafe fn read_linear_bgra(
    buf: &windows::Win32::Media::MediaFoundation::IMFMediaBuffer,
    width: usize,
    height: usize,
    scratch: &mut Vec<u32>,
) -> Result<ColorImage, String> {
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buf.Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|e| format!("Lock failed: {e}"))?;
    let img = if (cur_len as usize) >= width * height * 4 {
        bgra_to_color_image(ptr, (width * 4) as isize, width, height, scratch)
    } else {
        ColorImage::new([width.max(1), height.max(1)], Color32::BLACK)
    };
    let _ = buf.Unlock();
    Ok(img)
}

unsafe fn read_cpu_nv12(
    buf: &windows::Win32::Media::MediaFoundation::IMFMediaBuffer,
    width: usize,
    height: usize,
) -> Result<ColorImage, String> {
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buf.Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|e| format!("NV12 Lock failed: {e}"))?;
    let needed = width * height + (width * height) / 2;
    let mut pixels = vec![Color32::BLACK; width * height];
    if (cur_len as usize) >= needed {
        let data = std::slice::from_raw_parts(ptr, cur_len as usize);
        let y_plane = &data[..width * height];
        let uv_plane = &data[width * height..];
        for cy in 0..(height / 2) {
            let y0 = (cy * 2) * width;
            let y1 = y0 + width;
            let uv_row = cy * width;
            for cx in 0..(width / 2) {
                let u = uv_plane[uv_row + cx * 2] as i32 - 128;
                let v = uv_plane[uv_row + cx * 2 + 1] as i32 - 128;
                let rv = 459 * v + 128;
                let guv = -55 * u - 136 * v + 128;
                let bu = 541 * u + 128;
                for &p in &[y0 + cx * 2, y0 + cx * 2 + 1, y1 + cx * 2, y1 + cx * 2 + 1] {
                    let c = 298 * (y_plane[p] as i32 - 16);
                    pixels[p] = Color32::from_rgb(
                        ((c + rv) >> 8).clamp(0, 255) as u8,
                        ((c + guv) >> 8).clamp(0, 255) as u8,
                        ((c + bu) >> 8).clamp(0, 255) as u8,
                    );
                }
            }
        }
    }
    let _ = buf.Unlock();
    Ok(ColorImage {
        size: [width, height],
        pixels,
    })
}
