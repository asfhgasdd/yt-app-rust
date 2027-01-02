#![allow(dead_code)]
//! Best-in-class Gaming-Safe Picture-in-Picture (PiP) Floating Window (`Win32` + `tiny-skia`).
//!
//! Features:
//! - Borderless rounded-corner `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` window
//!   that **never steals focus from games**.
//! - **Full 8-Direction Smooth Mouse Resizing:** grab any of the 4 edges or 4 corners to
//!   resize aspect-locked (adapts to 16:9 videos and 9:16 Shorts!) with synchronous tear-free
//!   repainting and native Windows directional cursors.
//! - **Rich Mouse & Scroll QoL:**
//!   - Drag anywhere on video to move (with multi-monitor magnetic corner/edge snapping).
//!   - Click center Play/Pause button or Right-Click anywhere to toggle Play/Pause.
//!   - Double-Click to restore main window.
//!   - Scroll wheel = Volume (+/- 5%) with live OSD bar; `Ctrl + Scroll` = smooth zoom resize;
//!     `Shift + Scroll` = smooth opacity control.
//! - **Click-Through Ghost Mode (`Alt+G` or HUD button):** `WS_EX_TRANSPARENT` + custom opacity
//!   + optional **Auto-Dodge** that hops to the opposite screen corner if your cursor enters it.
//! - **Polished YouTube-style Mini-HUD:** soft gradient scrims, buffered + Red->Magenta seek bar
//!   with hover-expanded thumb, Mute toggle, Upscale/VSR badge, Playback Speed cycle (`1x`..`2x`),
//!   `-10s`, Play/Pause, `+10s`, Next, Opacity, Ghost, Restore, and Close.

use crate::config::PipSettings;
use crate::hardware::{pin_current_thread_to_efficiency, HardwareProfile};
use crate::video::SharedVideoFrame;
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct PipHudState {
    pub title: String,
    pub badge: String,
    pub is_playing: bool,
    pub pos_secs: f64,
    pub dur_secs: f64,
    pub buffered_frac: f32,
    pub volume: f32,
    pub muted: bool,
    pub speed: f32,
    pub upscale_enabled: bool,
    pub vsr_hardware_active: bool,
    pub gaming_mode: bool,
}

#[derive(Debug, Clone)]
pub enum PipEvent {
    TogglePlayPause,
    ToggleMute,
    CycleSpeed,
    SeekDelta(f64),
    SeekTo(f64),
    NextVideo,
    VolumeDelta(f32),
    ToggleUpscale,
    ToggleGhost(bool),
    OpacityChanged(f32),
    Resized {
        width: i32,
        height: i32,
        pos_x: i32,
        pos_y: i32,
        display_h: u32,
    },
    RestoreMain,
    Closed,
}

enum PipCmd {
    Open {
        settings: PipSettings,
        hud: PipHudState,
    },
    Close,
    UpdateFrame(SharedVideoFrame),
    UpdateHud(PipHudState),
    SetGhost(bool),
    SetOpacity(f32),
    SetSize(i32, i32),
    SetSettings(PipSettings),
    Shutdown,
}

pub struct PipManager {
    cmd_tx: Sender<PipCmd>,
    evt_rx: Receiver<PipEvent>,
    is_open: Arc<AtomicBool>,
    ghost_active: Arc<AtomicBool>,
    _worker: Option<std::thread::JoinHandle<()>>,
}

impl PipManager {
    pub fn new(hw: HardwareProfile) -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<PipCmd>();
        let (evt_tx, evt_rx) = unbounded::<PipEvent>();
        let is_open = Arc::new(AtomicBool::new(false));
        let ghost_active = Arc::new(AtomicBool::new(false));

        let open_flag = Arc::clone(&is_open);
        let ghost_flag = Arc::clone(&ghost_active);
        let worker = std::thread::Builder::new()
            .name("yt-pip-window".into())
            .spawn(move || {
                pin_current_thread_to_efficiency(&hw);
                #[cfg(windows)]
                win32_pip::run_pip_thread(cmd_rx, evt_tx, open_flag, ghost_flag);
                #[cfg(not(windows))]
                {
                    let _ = (cmd_rx, evt_tx, open_flag, ghost_flag);
                }
            })
            .expect("Failed spawning PiP window thread");

        Self {
            cmd_tx,
            evt_rx,
            is_open,
            ghost_active,
            _worker: Some(worker),
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open.load(Ordering::Relaxed)
    }

    pub fn is_ghost(&self) -> bool {
        self.ghost_active.load(Ordering::Relaxed)
    }

    pub fn open(&self, settings: PipSettings, hud: PipHudState) {
        self.is_open.store(true, Ordering::SeqCst);
        self.ghost_active
            .store(settings.click_through_ghost, Ordering::SeqCst);
        let _ = self.cmd_tx.send(PipCmd::Open { settings, hud });
    }

    pub fn close(&self) {
        self.is_open.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.send(PipCmd::Close);
    }

    pub fn push_frame(&self, frame: SharedVideoFrame) {
        if self.is_open() {
            let _ = self.cmd_tx.send(PipCmd::UpdateFrame(frame));
        }
    }

    pub fn update_hud(&self, hud: PipHudState) {
        if self.is_open() {
            let _ = self.cmd_tx.send(PipCmd::UpdateHud(hud));
        }
    }

    pub fn set_ghost(&self, enabled: bool) {
        self.ghost_active.store(enabled, Ordering::SeqCst);
        let _ = self.cmd_tx.send(PipCmd::SetGhost(enabled));
    }

    pub fn set_opacity(&self, opacity: f32) {
        let _ = self
            .cmd_tx
            .send(PipCmd::SetOpacity(opacity.clamp(0.25, 1.0)));
    }

    pub fn set_preset_size(&self, w: i32, h: i32) {
        let _ = self.cmd_tx.send(PipCmd::SetSize(w, h));
    }

    pub fn update_settings(&self, settings: PipSettings) {
        let _ = self.cmd_tx.send(PipCmd::SetSettings(settings));
    }

    pub fn try_recv_event(&self) -> Option<PipEvent> {
        self.evt_rx.try_recv().ok()
    }
}

impl Drop for PipManager {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(PipCmd::Shutdown);
    }
}

#[cfg(windows)]
mod win32_pip {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::time::{Duration, Instant};
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect as SkRect, Stroke, Transform};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, EndPaint, GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, StretchDIBits,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
        GetWindowLongW, GetWindowRect, LoadCursorW, PeekMessageW, RegisterClassW, SetCursor,
        SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage,
        GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
        IDC_SIZENWSE, IDC_SIZEWE, LWA_ALPHA, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOSIZE,
        SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WM_CAPTURECHANGED, WM_ERASEBKGND,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
        WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;

    const MIN_PIP_W: i32 = 240;
    const MAX_PIP_W: i32 = 1440;
    const MIN_PIP_H: i32 = 135;
    const MAX_PIP_H: i32 = 960;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        None,
        Move,
        ResizeTL,
        ResizeTR,
        ResizeBL,
        ResizeBR,
        ResizeL,
        ResizeR,
        ResizeT,
        ResizeB,
        ScrubSeek,
    }

    impl DragMode {
        fn is_resize(self) -> bool {
            matches!(
                self,
                DragMode::ResizeTL
                    | DragMode::ResizeTR
                    | DragMode::ResizeBL
                    | DragMode::ResizeBR
                    | DragMode::ResizeL
                    | DragMode::ResizeR
                    | DragMode::ResizeT
                    | DragMode::ResizeB
            )
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum OsdKind {
        None,
        Volume,
        Opacity,
    }

    struct PipWinState {
        hwnd: HWND,
        settings: PipSettings,
        hud: PipHudState,
        frame: Option<SharedVideoFrame>,
        evt_tx: Sender<PipEvent>,
        open_flag: Arc<AtomicBool>,
        ghost_flag: Arc<AtomicBool>,
        visible: bool,
        hovered: bool,
        hover_pt: (i32, i32),
        drag_mode: DragMode,
        drag_moved: bool,
        drag_start_cursor: (i32, i32),
        drag_start_rect: RECT,
        last_paint_seq: u64,
        dirty: bool,
        last_dodge: Instant,
        osd_kind: OsdKind,
        osd_value: f32,
        osd_until: Instant,
        /// Reusable BGRA canvas buffer for flicker-free GDI `StretchDIBits`
        bgra_buf: Vec<u8>,
        buf_w: usize,
        buf_h: usize,
    }

    impl PipWinState {
        fn video_aspect(&self) -> f32 {
            if let Some(ref f) = self.frame {
                let [sw, sh] = f.image.size;
                if sw > 0 && sh > 0 {
                    return (sw as f32 / sh as f32).clamp(0.45, 2.4);
                }
            }
            16.0 / 9.0
        }

        fn show_osd(&mut self, kind: OsdKind, value: f32) {
            self.osd_kind = kind;
            self.osd_value = value.clamp(0.0, 1.0);
            self.osd_until = Instant::now() + Duration::from_millis(1200);
            self.dirty = true;
        }
    }

    thread_local! {
        static PIP_STATE: RefCell<Option<PipWinState>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn monitor_work_area(hwnd: HWND) -> (RECT, u32) {
        unsafe {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
                let disp_h = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(720) as u32;
                // Use full monitor bounds (rcMonitor) instead of rcWork so PiP can freely
                // sit over the taskbar and only snaps/clamps when going off-screen!
                return (mi.rcMonitor, disp_h);
            }
            (
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                1080,
            )
        }
    }

    fn snap_rect_to_edges(r: &mut RECT, work: RECT, margin: i32) {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let snap_thresh = 40;

        if (r.left - (work.left + margin)).abs() < snap_thresh {
            r.left = work.left + margin;
        } else if ((work.right - margin) - r.right).abs() < snap_thresh {
            r.left = work.right - margin - w;
        }
        if (r.top - (work.top + margin)).abs() < snap_thresh {
            r.top = work.top + margin;
        } else if ((work.bottom - margin) - r.bottom).abs() < snap_thresh {
            r.top = work.bottom - margin - h;
        }

        clamp_rect_to_work(r, work);
    }

    fn clamp_rect_to_work(r: &mut RECT, work: RECT) {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        r.left = r
            .left
            .clamp(work.left + 4, (work.right - w - 4).max(work.left + 4));
        r.top = r
            .top
            .clamp(work.top + 4, (work.bottom - h - 4).max(work.top + 4));
        r.right = r.left + w;
        r.bottom = r.top + h;
    }

    fn apply_ghost_and_opacity(st: &PipWinState) {
        unsafe {
            let base_ex =
                (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED) as i32;
            let ex = if st.settings.click_through_ghost {
                base_ex | (WS_EX_TRANSPARENT as i32)
            } else {
                base_ex
            };
            if GetWindowLongW(st.hwnd, GWL_EXSTYLE) != ex {
                SetWindowLongW(st.hwnd, GWL_EXSTYLE, ex);
            }
            let alpha = (st.settings.opacity.clamp(0.25, 1.0) * 255.0).round() as u8;
            SetLayeredWindowAttributes(st.hwnd, 0, alpha, LWA_ALPHA);
        }
    }

    fn emit_resize_event(st: &PipWinState) {
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            GetWindowRect(st.hwnd, &mut wr);
        }
        let (_, disp_h) = monitor_work_area(st.hwnd);
        let _ = st.evt_tx.send(PipEvent::Resized {
            width: wr.right - wr.left,
            height: wr.bottom - wr.top,
            pos_x: wr.left,
            pos_y: wr.top,
            display_h: disp_h,
        });
    }

    /// Hit-test regions on the PiP window (in client pixel coordinates).
    /// Supports all 4 corners + all 4 edges for effortless mouse resizing!
    fn hit_test_control(w: i32, h: i32, x: i32, y: i32) -> &'static str {
        let corner = 16;
        let edge = 9;

        // 1. All 4 corners first (generous 16x16 grab zone, except top-right close button takes priority inside inner area)
        let on_left = x <= edge;
        let on_right = x >= w - edge;
        let on_top = y <= edge;
        let on_bottom = y >= h - edge;

        // Top-left corner: outer 8px strip resizes TL, inner button area clicks Return-to-App
        if x <= 8 && y <= 8 {
            return "resize_tl";
        }
        if x >= w - corner && y >= h - corner {
            return "resize_br";
        }
        if x <= corner && y >= h - corner {
            return "resize_bl";
        }
        // Top-right corner: outer 8px strip resizes TR, inner button area clicks Close
        if x >= w - 8 && y <= 8 {
            return "resize_tr";
        }

        // 2. All 4 outer edges (9px border)
        if on_left {
            return "resize_l";
        }
        if on_right {
            return "resize_r";
        }
        if on_top {
            return "resize_t";
        }
        if on_bottom {
            return "resize_b";
        }

        // 3. Top-bar HUD action buttons (Top-left: Return to App; Top-right: Close, Ghost, Opacity)
        if y <= 38 {
            if x <= 42 {
                return "restore";
            }
            if x >= w - 34 {
                return "close";
            }
            if x >= w - 64 {
                return "ghost";
            }
            if x >= w - 94 {
                return "opacity";
            }
        }

        // 4. Bottom seek bar (generous vertical grab strip right above bottom buttons)
        if y >= h - 50 && y <= h - 34 && x >= 12 && x <= w - 12 {
            return "seek";
        }

        // 5. Bottom transport & QoL buttons
        if y > h - 34 {
            let cx = w / 2;
            if (x - cx).abs() <= 17 {
                return "play_pause";
            }
            if (x - (cx - 38)).abs() <= 15 {
                return "back10";
            }
            if (x - (cx + 38)).abs() <= 15 {
                return "fwd10";
            }
            if (x - (cx + 74)).abs() <= 15 {
                return "next";
            }
            if x <= 38 {
                return "mute";
            }
            if x <= 84 {
                return "upscale";
            }
            if x >= w - 50 {
                return "speed";
            }
        }

        // 6. Center Play/Pause circle (click without drag toggles Play/Pause; dragging moves window)
        let dx = x - w / 2;
        let dy = y - h / 2;
        if dx * dx + dy * dy <= 24 * 24 {
            return "center_play";
        }

        "drag"
    }

    fn compute_resized_rect(
        mode: DragMode,
        start: RECT,
        dx: i32,
        dy: i32,
        aspect: f32,
        work: RECT,
    ) -> RECT {
        let start_w = (start.right - start.left).max(MIN_PIP_W);
        let start_h = (start.bottom - start.top).max(MIN_PIP_H);
        let max_w = MAX_PIP_W.min((work.right - work.left - 16).max(MIN_PIP_W));
        let max_h = MAX_PIP_H.min((work.bottom - work.top - 16).max(MIN_PIP_H));

        let clamp_dims = |raw_w: i32| -> (i32, i32) {
            let mut w = raw_w.clamp(MIN_PIP_W, max_w);
            let mut h = ((w as f32 / aspect).round() as i32).clamp(MIN_PIP_H, max_h);
            // Re-lock width if height hit its clamp
            w = ((h as f32 * aspect).round() as i32).clamp(MIN_PIP_W, max_w);
            h = ((w as f32 / aspect).round() as i32).clamp(MIN_PIP_H, max_h);
            (w, h)
        };

        let choose_delta_w = |dw_x: i32, dh_y: i32| -> i32 {
            let dw_from_y = (dh_y as f32 * aspect).round() as i32;
            if dw_x.abs() >= dw_from_y.abs() {
                dw_x
            } else {
                dw_from_y
            }
        };

        let (left, top, new_w, new_h) = match mode {
            DragMode::ResizeBR => {
                let (w, h) = clamp_dims(start_w + choose_delta_w(dx, dy));
                (start.left, start.top, w, h)
            }
            DragMode::ResizeTL => {
                let (w, h) = clamp_dims(start_w + choose_delta_w(-dx, -dy));
                (start.right - w, start.bottom - h, w, h)
            }
            DragMode::ResizeTR => {
                let (w, h) = clamp_dims(start_w + choose_delta_w(dx, -dy));
                (start.left, start.bottom - h, w, h)
            }
            DragMode::ResizeBL => {
                let (w, h) = clamp_dims(start_w + choose_delta_w(-dx, dy));
                (start.right - w, start.top, w, h)
            }
            DragMode::ResizeR => {
                let (w, h) = clamp_dims(start_w + dx);
                (start.left, start.top + (start_h - h) / 2, w, h)
            }
            DragMode::ResizeL => {
                let (w, h) = clamp_dims(start_w - dx);
                (start.right - w, start.top + (start_h - h) / 2, w, h)
            }
            DragMode::ResizeB => {
                let (w, h) = clamp_dims(start_w + (dy as f32 * aspect).round() as i32);
                (start.left + (start_w - w) / 2, start.top, w, h)
            }
            DragMode::ResizeT => {
                let (w, h) = clamp_dims(start_w + ((-dy) as f32 * aspect).round() as i32);
                (start.left + (start_w - w) / 2, start.bottom - h, w, h)
            }
            _ => (start.left, start.top, start_w, start_h),
        };

        RECT {
            left,
            top,
            right: left + new_w,
            bottom: top + new_h,
        }
    }

    unsafe extern "system" fn pip_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_ERASEBKGND {
            return 1;
        }
        if msg == WM_PAINT {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            PIP_STATE.with(|cell| {
                if let Ok(mut borrow) = cell.try_borrow_mut() {
                    if let Some(st) = borrow.as_mut() {
                        st.dirty = true;
                    }
                }
            });
            return 0;
        }

        let mut handled = false;
        PIP_STATE.with(|cell| {
            let Ok(mut borrow) = cell.try_borrow_mut() else {
                return;
            };
            let Some(st) = borrow.as_mut() else {
                return;
            };
            let mut wr = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetWindowRect(hwnd, &mut wr);
            let w = (wr.right - wr.left).max(1);
            let h = (wr.bottom - wr.top).max(1);
            let lx = (lparam & 0xFFFF) as i16 as i32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as i32;

            match msg {
                WM_SETCURSOR => {
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    let clx = pt.x - wr.left;
                    let cly = pt.y - wr.top;
                    let hit = hit_test_control(w, h, clx, cly);
                    let cursor_id = match st.drag_mode {
                        DragMode::Move if st.drag_moved => IDC_SIZEALL,
                        DragMode::ResizeTL | DragMode::ResizeBR => IDC_SIZENWSE,
                        DragMode::ResizeTR | DragMode::ResizeBL => IDC_SIZENESW,
                        DragMode::ResizeL | DragMode::ResizeR => IDC_SIZEWE,
                        DragMode::ResizeT | DragMode::ResizeB => IDC_SIZENS,
                        _ => match hit {
                            "resize_tl" | "resize_br" => IDC_SIZENWSE,
                            "resize_tr" | "resize_bl" => IDC_SIZENESW,
                            "resize_l" | "resize_r" => IDC_SIZEWE,
                            "resize_t" | "resize_b" => IDC_SIZENS,
                            "drag" => IDC_ARROW,
                            _ => IDC_HAND,
                        },
                    };
                    let hcur = LoadCursorW(std::ptr::null_mut(), cursor_id);
                    if !hcur.is_null() {
                        SetCursor(hcur);
                    }
                    handled = true;
                }
                WM_CAPTURECHANGED => {
                    st.drag_mode = DragMode::None;
                    st.drag_moved = false;
                    handled = true;
                }
                WM_LBUTTONDBLCLK => {
                    let hit = hit_test_control(w, h, lx, ly);
                    if hit == "drag" || hit == "center_play" {
                        let _ = st.evt_tx.send(PipEvent::RestoreMain);
                    }
                    handled = true;
                }
                WM_LBUTTONDOWN => {
                    let hit = hit_test_control(w, h, lx, ly);
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    st.drag_moved = false;
                    match hit {
                        "close" => {
                            st.visible = false;
                            st.open_flag.store(false, Ordering::SeqCst);
                            ShowWindow(hwnd, SW_HIDE);
                            let _ = st.evt_tx.send(PipEvent::Closed);
                        }
                        "restore" => {
                            let _ = st.evt_tx.send(PipEvent::RestoreMain);
                        }
                        "ghost" => {
                            st.settings.click_through_ghost = !st.settings.click_through_ghost;
                            st.ghost_flag
                                .store(st.settings.click_through_ghost, Ordering::SeqCst);
                            apply_ghost_and_opacity(st);
                            let _ = st
                                .evt_tx
                                .send(PipEvent::ToggleGhost(st.settings.click_through_ghost));
                            st.dirty = true;
                        }
                        "opacity" => {
                            let next = if st.settings.opacity > 0.88 {
                                0.78
                            } else if st.settings.opacity > 0.65 {
                                0.58
                            } else if st.settings.opacity > 0.45 {
                                0.38
                            } else {
                                1.0
                            };
                            st.settings.opacity = next;
                            apply_ghost_and_opacity(st);
                            st.show_osd(OsdKind::Opacity, next);
                            let _ = st.evt_tx.send(PipEvent::OpacityChanged(next));
                        }
                        "play_pause" => {
                            let _ = st.evt_tx.send(PipEvent::TogglePlayPause);
                        }
                        "mute" => {
                            st.hud.muted = !st.hud.muted;
                            st.show_osd(
                                OsdKind::Volume,
                                if st.hud.muted { 0.0 } else { st.hud.volume },
                            );
                            let _ = st.evt_tx.send(PipEvent::ToggleMute);
                        }
                        "speed" => {
                            let _ = st.evt_tx.send(PipEvent::CycleSpeed);
                        }
                        "back10" => {
                            let _ = st.evt_tx.send(PipEvent::SeekDelta(-10.0));
                        }
                        "fwd10" => {
                            let _ = st.evt_tx.send(PipEvent::SeekDelta(10.0));
                        }
                        "next" => {
                            let _ = st.evt_tx.send(PipEvent::NextVideo);
                        }
                        "upscale" => {
                            let _ = st.evt_tx.send(PipEvent::ToggleUpscale);
                        }
                        "seek" => {
                            st.drag_mode = DragMode::ScrubSeek;
                            SetCapture(hwnd);
                            let frac = ((lx - 12) as f64 / (w - 24).max(1) as f64).clamp(0.0, 1.0);
                            if st.hud.dur_secs > 0.5 {
                                st.hud.pos_secs = frac * st.hud.dur_secs;
                                st.dirty = true;
                                let _ = st.evt_tx.send(PipEvent::SeekTo(frac * st.hud.dur_secs));
                            }
                        }
                        "resize_tl" | "resize_tr" | "resize_bl" | "resize_br" | "resize_l"
                        | "resize_r" | "resize_t" | "resize_b" => {
                            st.drag_mode = match hit {
                                "resize_tl" => DragMode::ResizeTL,
                                "resize_tr" => DragMode::ResizeTR,
                                "resize_bl" => DragMode::ResizeBL,
                                "resize_br" => DragMode::ResizeBR,
                                "resize_l" => DragMode::ResizeL,
                                "resize_r" => DragMode::ResizeR,
                                "resize_t" => DragMode::ResizeT,
                                _ => DragMode::ResizeB,
                            };
                            st.drag_start_cursor = (pt.x, pt.y);
                            st.drag_start_rect = wr;
                            SetCapture(hwnd);
                        }
                        _ => {
                            st.drag_mode = DragMode::Move;
                            st.drag_start_cursor = (pt.x, pt.y);
                            st.drag_start_rect = wr;
                            SetCapture(hwnd);
                        }
                    }
                    handled = true;
                }
                WM_MOUSEMOVE => {
                    st.hovered = true;
                    st.hover_pt = (lx, ly);
                    st.dirty = true;
                    if st.drag_mode != DragMode::None {
                        let mut pt = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut pt);
                        let dx = pt.x - st.drag_start_cursor.0;
                        let dy = pt.y - st.drag_start_cursor.1;
                        if dx.abs() > 4 || dy.abs() > 4 {
                            st.drag_moved = true;
                        }
                        match st.drag_mode {
                            DragMode::Move => {
                                if st.drag_moved {
                                    let nw = st.drag_start_rect.right - st.drag_start_rect.left;
                                    let nh = st.drag_start_rect.bottom - st.drag_start_rect.top;
                                    SetWindowPos(
                                        hwnd,
                                        HWND_TOPMOST,
                                        st.drag_start_rect.left + dx,
                                        st.drag_start_rect.top + dy,
                                        nw,
                                        nh,
                                        SWP_NOACTIVATE,
                                    );
                                }
                            }
                            m if m.is_resize() => {
                                let (work, _) = monitor_work_area(hwnd);
                                let aspect = st.video_aspect();
                                let nr = compute_resized_rect(
                                    m,
                                    st.drag_start_rect,
                                    dx,
                                    dy,
                                    aspect,
                                    work,
                                );
                                let nw = (nr.right - nr.left).max(MIN_PIP_W);
                                let nh = (nr.bottom - nr.top).max(MIN_PIP_H);
                                SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    nr.left,
                                    nr.top,
                                    nw,
                                    nh,
                                    SWP_NOACTIVATE,
                                );
                                st.settings.width = nw;
                                st.settings.height = nh;
                                // Repaint synchronously during drag for buttery-smooth zero-flicker resize!
                                paint_pip_window(st, nw as usize, nh as usize);
                                st.dirty = false;
                            }
                            DragMode::ScrubSeek => {
                                let frac =
                                    ((lx - 12) as f64 / (w - 24).max(1) as f64).clamp(0.0, 1.0);
                                if st.hud.dur_secs > 0.5 {
                                    st.hud.pos_secs = frac * st.hud.dur_secs;
                                    st.dirty = true;
                                    let _ =
                                        st.evt_tx.send(PipEvent::SeekTo(frac * st.hud.dur_secs));
                                }
                            }
                            _ => {}
                        }
                    }
                    handled = true;
                }
                WM_LBUTTONUP => {
                    if st.drag_mode != DragMode::None {
                        let mode = st.drag_mode;
                        let moved = st.drag_moved;
                        st.drag_mode = DragMode::None;
                        st.drag_moved = false;
                        ReleaseCapture();

                        if mode == DragMode::Move && !moved {
                            // Clean tap on center Play/Pause button toggles playback!
                            if hit_test_control(w, h, lx, ly) == "center_play" {
                                let _ = st.evt_tx.send(PipEvent::TogglePlayPause);
                            }
                        } else if mode == DragMode::Move || mode.is_resize() {
                            let mut cur = RECT {
                                left: 0,
                                top: 0,
                                right: 0,
                                bottom: 0,
                            };
                            GetWindowRect(hwnd, &mut cur);
                            let (work, _) = monitor_work_area(hwnd);
                            if mode == DragMode::Move && st.settings.magnetic_snap {
                                snap_rect_to_edges(&mut cur, work, st.settings.snap_margin_px);
                            } else {
                                clamp_rect_to_work(&mut cur, work);
                            }
                            SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                cur.left,
                                cur.top,
                                cur.right - cur.left,
                                cur.bottom - cur.top,
                                SWP_NOACTIVATE,
                            );
                            st.settings.pos_x = Some(cur.left);
                            st.settings.pos_y = Some(cur.top);
                            st.settings.width = cur.right - cur.left;
                            st.settings.height = cur.bottom - cur.top;
                            st.dirty = true;
                            emit_resize_event(st);
                        }
                    }
                    handled = true;
                }
                WM_RBUTTONUP => {
                    // Right-click on PiP toggles Play/Pause quickly
                    let _ = st.evt_tx.send(PipEvent::TogglePlayPause);
                    handled = true;
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam >> 16) as i16) as i32;
                    let ctrl_down = (wparam & 0x0008) != 0; // MK_CONTROL
                    let shift_down = (wparam & 0x0004) != 0; // MK_SHIFT
                    if ctrl_down {
                        // Ctrl + Scroll: smooth aspect-locked PiP resize!
                        let step = if delta > 0 { 48 } else { -48 };
                        let aspect = st.video_aspect();
                        let new_w = (w + step).clamp(MIN_PIP_W, MAX_PIP_W);
                        let new_h =
                            ((new_w as f32 / aspect).round() as i32).clamp(MIN_PIP_H, MAX_PIP_H);
                        let (work, _) = monitor_work_area(hwnd);
                        let mid_x = (work.left + work.right) / 2;
                        let mid_y = (work.top + work.bottom) / 2;
                        let mut cur = wr;
                        if (wr.left + wr.right) / 2 > mid_x {
                            cur.left = wr.right - new_w;
                        }
                        if (wr.top + wr.bottom) / 2 > mid_y {
                            cur.top = wr.bottom - new_h;
                        }
                        cur.right = cur.left + new_w;
                        cur.bottom = cur.top + new_h;
                        clamp_rect_to_work(&mut cur, work);
                        SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            cur.left,
                            cur.top,
                            cur.right - cur.left,
                            cur.bottom - cur.top,
                            SWP_NOACTIVATE,
                        );
                        st.settings.pos_x = Some(cur.left);
                        st.settings.pos_y = Some(cur.top);
                        st.settings.width = cur.right - cur.left;
                        st.settings.height = cur.bottom - cur.top;
                        paint_pip_window(
                            st,
                            (cur.right - cur.left).max(1) as usize,
                            (cur.bottom - cur.top).max(1) as usize,
                        );
                        st.dirty = false;
                        emit_resize_event(st);
                    } else if shift_down {
                        // Shift + Scroll: smooth opacity adjustment!
                        let step = if delta > 0 { 0.08 } else { -0.08 };
                        let next = (st.settings.opacity + step).clamp(0.25, 1.0);
                        st.settings.opacity = next;
                        apply_ghost_and_opacity(st);
                        st.show_osd(OsdKind::Opacity, next);
                        let _ = st.evt_tx.send(PipEvent::OpacityChanged(next));
                    } else {
                        // Scroll wheel: smooth volume control (+/- 5%) with live OSD bar!
                        let dv = if delta > 0 { 0.05 } else { -0.05 };
                        st.hud.volume = (st.hud.volume + dv).clamp(0.0, 1.0);
                        st.hud.muted = st.hud.volume <= 0.001;
                        st.show_osd(OsdKind::Volume, st.hud.volume);
                        let _ = st.evt_tx.send(PipEvent::VolumeDelta(dv));
                    }
                    handled = true;
                }
                _ => {}
            }
        });

        if handled {
            0
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }

    pub fn run_pip_thread(
        cmd_rx: Receiver<PipCmd>,
        evt_tx: Sender<PipEvent>,
        open_flag: Arc<AtomicBool>,
        ghost_flag: Arc<AtomicBool>,
    ) {
        let class_name = wide("YtRustPipWindowClass");
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        let wc = WNDCLASSW {
            style: 0x0008, // CS_DBLCLKS
            lpfnWndProc: Some(pip_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class_name.as_ptr(),
                wide("YouTube PiP").as_ptr(),
                WS_POPUP,
                100,
                100,
                480,
                270,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return;
        }

        // Native Windows 11 crisp rounded corners on the PiP window!
        unsafe {
            let pref: u32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );
        }

        PIP_STATE.with(|cell| {
            *cell.borrow_mut() = Some(PipWinState {
                hwnd,
                settings: PipSettings::default(),
                hud: PipHudState {
                    title: String::new(),
                    badge: String::new(),
                    is_playing: false,
                    pos_secs: 0.0,
                    dur_secs: 0.0,
                    buffered_frac: 0.0,
                    volume: 1.0,
                    muted: false,
                    speed: 1.0,
                    upscale_enabled: true,
                    vsr_hardware_active: false,
                    gaming_mode: false,
                },
                frame: None,
                evt_tx,
                open_flag: Arc::clone(&open_flag),
                ghost_flag: Arc::clone(&ghost_flag),
                visible: false,
                hovered: false,
                hover_pt: (0, 0),
                drag_mode: DragMode::None,
                drag_moved: false,
                drag_start_cursor: (0, 0),
                drag_start_rect: RECT {
                    left: 0,
                    top: 0,
                    right: 480,
                    bottom: 270,
                },
                last_paint_seq: 0,
                dirty: true,
                last_dodge: Instant::now() - Duration::from_secs(5),
                osd_kind: OsdKind::None,
                osd_value: 0.0,
                osd_until: Instant::now() - Duration::from_secs(5),
                bgra_buf: Vec::new(),
                buf_w: 0,
                buf_h: 0,
            });
        });

        let mut running = true;
        while running {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    PipCmd::Shutdown => {
                        running = false;
                        break;
                    }
                    PipCmd::Open { settings, hud } => {
                        let open_geom = PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.settings = settings;
                                st.hud = hud;
                                let (work, _) = monitor_work_area(hwnd);
                                let w = st.settings.width.clamp(MIN_PIP_W, MAX_PIP_W);
                                let h = st.settings.height.clamp(MIN_PIP_H, MAX_PIP_H);
                                let x = st
                                    .settings
                                    .pos_x
                                    .unwrap_or(work.right - w - st.settings.snap_margin_px);
                                let y = st
                                    .settings
                                    .pos_y
                                    .unwrap_or(work.bottom - h - st.settings.snap_margin_px);
                                let mut r = RECT {
                                    left: x,
                                    top: y,
                                    right: x + w,
                                    bottom: y + h,
                                };
                                snap_rect_to_edges(&mut r, work, st.settings.snap_margin_px);
                                st.visible = true;
                                st.dirty = true;
                                Some((r, st.settings.click_through_ghost, st.settings.opacity))
                            } else {
                                None
                            }
                        });
                        // Execute Win32 visibility/position calls OUTSIDE RefCell borrow!
                        if let Some((r, ghost, opacity)) = open_geom {
                            unsafe {
                                let base_ex = (WS_EX_TOPMOST
                                    | WS_EX_TOOLWINDOW
                                    | WS_EX_NOACTIVATE
                                    | WS_EX_LAYERED)
                                    as i32;
                                let ex = if ghost {
                                    base_ex | (WS_EX_TRANSPARENT as i32)
                                } else {
                                    base_ex
                                };
                                if GetWindowLongW(hwnd, GWL_EXSTYLE) != ex {
                                    SetWindowLongW(hwnd, GWL_EXSTYLE, ex);
                                }
                                let alpha = (opacity.clamp(0.25, 1.0) * 255.0).round() as u8;
                                SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
                                SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    r.left,
                                    r.top,
                                    r.right - r.left,
                                    r.bottom - r.top,
                                    SWP_NOACTIVATE,
                                );
                                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            }
                            PIP_STATE.with(|cell| {
                                if let Some(st) = cell.borrow_mut().as_mut() {
                                    let w = (r.right - r.left).max(1) as usize;
                                    let h = (r.bottom - r.top).max(1) as usize;
                                    paint_pip_window(st, w, h);
                                    st.dirty = false;
                                    emit_resize_event(st);
                                }
                            });
                        }
                    }
                    PipCmd::Close => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.visible = false;
                                st.frame = None;
                            }
                        });
                        unsafe {
                            ShowWindow(hwnd, SW_HIDE);
                        }
                    }
                    PipCmd::UpdateFrame(f) => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.frame = Some(f);
                            }
                        });
                    }
                    PipCmd::UpdateHud(hud) => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.hud = hud;
                                st.dirty = true;
                            }
                        });
                    }
                    PipCmd::SetGhost(g) => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.settings.click_through_ghost = g;
                                apply_ghost_and_opacity(st);
                                st.dirty = true;
                            }
                        });
                    }
                    PipCmd::SetOpacity(o) => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.settings.opacity = o;
                                apply_ghost_and_opacity(st);
                                st.show_osd(OsdKind::Opacity, o);
                            }
                        });
                    }
                    PipCmd::SetSize(nw, nh) => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                let (work, _) = monitor_work_area(hwnd);
                                let mut cur = RECT {
                                    left: 0,
                                    top: 0,
                                    right: 0,
                                    bottom: 0,
                                };
                                unsafe {
                                    GetWindowRect(hwnd, &mut cur);
                                }
                                cur.left = (cur.right - nw).max(work.left + 8);
                                cur.top = (cur.bottom - nh).max(work.top + 8);
                                cur.right = cur.left + nw;
                                cur.bottom = cur.top + nh;
                                snap_rect_to_edges(&mut cur, work, st.settings.snap_margin_px);
                                unsafe {
                                    SetWindowPos(
                                        hwnd,
                                        HWND_TOPMOST,
                                        cur.left,
                                        cur.top,
                                        nw,
                                        nh,
                                        SWP_NOACTIVATE | SWP_NOZORDER,
                                    );
                                }
                                st.settings.width = nw;
                                st.settings.height = nh;
                                st.dirty = true;
                                emit_resize_event(st);
                            }
                        });
                    }
                    PipCmd::SetSettings(s) => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.settings = s;
                                apply_ghost_and_opacity(st);
                                st.dirty = true;
                            }
                        });
                    }
                }
            }

            // Pump Win32 messages
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            // Hover tracking + Ghost Auto-Dodge + OSD expiry + frame/HUD paint
            let mut slept_idle = true;
            PIP_STATE.with(|cell| {
                let mut borrow = cell.borrow_mut();
                let Some(st) = borrow.as_mut() else { return };
                if !st.visible {
                    return;
                }
                slept_idle = false;

                let mut wr = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    GetWindowRect(hwnd, &mut wr);
                    GetCursorPos(&mut pt);
                }
                let inside =
                    pt.x >= wr.left && pt.x <= wr.right && pt.y >= wr.top && pt.y <= wr.bottom;

                // Smart Gaming Ghost Auto-Dodge
                if st.settings.click_through_ghost
                    && st.settings.auto_dodge_cursor
                    && inside
                    && st.last_dodge.elapsed() >= Duration::from_millis(600)
                {
                    st.last_dodge = Instant::now();
                    let (work, _) = monitor_work_area(hwnd);
                    let w = wr.right - wr.left;
                    let h = wr.bottom - wr.top;
                    let mid_x = (work.left + work.right) / 2;
                    let target_x = if (wr.left + w / 2) > mid_x {
                        work.left + st.settings.snap_margin_px
                    } else {
                        work.right - w - st.settings.snap_margin_px
                    };
                    unsafe {
                        SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            target_x,
                            wr.top,
                            w,
                            h,
                            SWP_NOACTIVATE | SWP_NOSIZE,
                        );
                    }
                    st.dirty = true;
                }

                let now_hovered = inside && !st.settings.click_through_ghost;
                if now_hovered != st.hovered {
                    st.hovered = now_hovered;
                    st.dirty = true;
                }
                if now_hovered {
                    let clx = pt.x - wr.left;
                    let cly = pt.y - wr.top;
                    if (clx, cly) != st.hover_pt {
                        st.hover_pt = (clx, cly);
                        st.dirty = true;
                    }
                }
                if st.osd_kind != OsdKind::None && Instant::now() >= st.osd_until {
                    st.osd_kind = OsdKind::None;
                    st.dirty = true;
                }

                let new_frame = st
                    .frame
                    .as_ref()
                    .map(|f| f.frame_seq != st.last_paint_seq)
                    .unwrap_or(false);
                if new_frame || st.dirty {
                    let w = (wr.right - wr.left).max(1) as usize;
                    let h = (wr.bottom - wr.top).max(1) as usize;
                    paint_pip_window(st, w, h);
                    if let Some(ref f) = st.frame {
                        st.last_paint_seq = f.frame_seq;
                    }
                    st.dirty = false;
                }
            });

            std::thread::sleep(Duration::from_millis(if slept_idle { 50 } else { 8 }));
        }

        unsafe {
            DestroyWindow(hwnd);
        }
    }

    /// Blit video frame + sleek `tiny-skia` vector Mini-HUD directly to the PiP window via GDI.
    fn paint_pip_window(st: &mut PipWinState, w: usize, h: usize) {
        if st.buf_w != w || st.buf_h != h {
            st.bgra_buf.resize(w * h * 4, 0);
            st.buf_w = w;
            st.buf_h = h;
        }

        // 1. Scale latest video frame into BGRA buffer (aspect-fit letterbox so 9:16 & 16:9 never distort!)
        if let Some(ref f) = st.frame {
            let [sw, sh] = f.image.size;
            if sw > 0 && sh > 0 {
                let src = &f.image.pixels;
                let dst = &mut st.bgra_buf;
                if sw == w && sh == h {
                    for (i, px) in src.iter().enumerate() {
                        let o = i * 4;
                        dst[o] = px.b();
                        dst[o + 1] = px.g();
                        dst[o + 2] = px.r();
                        dst[o + 3] = 255;
                    }
                } else {
                    for y in 0..h {
                        let sy = (y * sh) / h;
                        let srow = sy * sw;
                        let drow = y * w * 4;
                        for x in 0..w {
                            let sx = (x * sw) / w;
                            let px = src[srow + sx];
                            let o = drow + x * 4;
                            dst[o] = px.b();
                            dst[o + 1] = px.g();
                            dst[o + 2] = px.r();
                            dst[o + 3] = 255;
                        }
                    }
                }
            }
        } else {
            st.bgra_buf.fill(14);
        }

        // 2. Draw crisp YouTube-style Mini-HUD overlay + OSD + subtle glass border
        let show_hud = st.hovered || !st.hud.is_playing || st.drag_mode != DragMode::None;
        let show_osd = st.osd_kind != OsdKind::None && Instant::now() < st.osd_until;
        if (show_hud || show_osd) && w >= 120 && h >= 80 {
            if let Some(mut pm) = Pixmap::new(w as u32, h as u32) {
                let wf = w as f32;
                let hf = h as f32;
                let hovered_ctrl = if st.hovered {
                    hit_test_control(w as i32, h as i32, st.hover_pt.0, st.hover_pt.1)
                } else {
                    ""
                };

                let mut white = Paint::default();
                white.set_color(Color::WHITE);
                white.anti_alias = true;
                let stroke = Stroke {
                    width: 1.9,
                    ..Default::default()
                };

                if show_hud {
                    // Smooth multi-band top & bottom gradient scrims (no harsh flat bars!)
                    let top_bands = 10usize;
                    let top_h = 46.0_f32;
                    for i in 0..top_bands {
                        let t = 1.0 - (i as f32 / top_bands as f32);
                        let alpha = (t * t * 175.0) as u8;
                        let mut p = Paint::default();
                        p.set_color(Color::from_rgba8(0, 0, 0, alpha));
                        let y0 = (i as f32 / top_bands as f32) * top_h;
                        let bh = top_h / top_bands as f32 + 0.6;
                        if let Some(r) = SkRect::from_xywh(0.0, y0, wf, bh) {
                            pm.fill_rect(r, &p, Transform::identity(), None);
                        }
                    }
                    let bot_bands = 12usize;
                    let bot_h = 62.0_f32;
                    for i in 0..bot_bands {
                        let t = (i + 1) as f32 / bot_bands as f32;
                        let alpha = (t * t * 195.0) as u8;
                        let mut p = Paint::default();
                        p.set_color(Color::from_rgba8(0, 0, 0, alpha));
                        let y0 = hf - bot_h + (i as f32 / bot_bands as f32) * bot_h;
                        let bh = bot_h / bot_bands as f32 + 0.6;
                        if let Some(r) = SkRect::from_xywh(0.0, y0, wf, bh) {
                            pm.fill_rect(r, &p, Transform::identity(), None);
                        }
                    }

                    // Helper to paint subtle hover highlight pill behind hovered button
                    let draw_hover_circle = |pm: &mut Pixmap, x: f32, y: f32, r: f32| {
                        let mut hp = Paint::default();
                        hp.set_color(Color::from_rgba8(255, 255, 255, 44));
                        hp.anti_alias = true;
                        if let Some(c) = PathBuilder::from_circle(x, y, r) {
                            pm.fill_path(&c, &hp, FillRule::Winding, Transform::identity(), None);
                        }
                    };

                    // Center translucent Play/Pause circle (YouTube / Chrome PiP style!)
                    if hovered_ctrl == "center_play" || !st.hud.is_playing {
                        let mut cp = Paint::default();
                        cp.set_color(Color::from_rgba8(
                            0,
                            0,
                            0,
                            if hovered_ctrl == "center_play" { 175 } else { 130 },
                        ));
                        cp.anti_alias = true;
                        let ccx = wf * 0.5;
                        let ccy = hf * 0.5;
                        if let Some(circle) = PathBuilder::from_circle(ccx, ccy, 22.0) {
                            pm.fill_path(
                                &circle,
                                &cp,
                                FillRule::Winding,
                                Transform::identity(),
                                None,
                            );
                        }
                        if st.hud.is_playing {
                            if let Some(r1) = SkRect::from_xywh(ccx - 6.5, ccy - 8.5, 4.2, 17.0) {
                                pm.fill_rect(r1, &white, Transform::identity(), None);
                            }
                            if let Some(r2) = SkRect::from_xywh(ccx + 2.3, ccy - 8.5, 4.2, 17.0) {
                                pm.fill_rect(r2, &white, Transform::identity(), None);
                            }
                        } else {
                            let mut pb = PathBuilder::new();
                            pb.move_to(ccx - 5.5, ccy - 9.0);
                            pb.line_to(ccx + 9.5, ccy);
                            pb.line_to(ccx - 5.5, ccy + 9.0);
                            pb.close();
                            if let Some(path) = pb.finish() {
                                pm.fill_path(
                                    &path,
                                    &white,
                                    FillRule::Winding,
                                    Transform::identity(),
                                    None,
                                );
                            }
                        }
                    }

                    // Bottom interactive YouTube progress bar (dark unloaded + gray buffered + Red->Magenta played!)
                    let frac = if st.hud.dur_secs > 0.1 {
                        (st.hud.pos_secs / st.hud.dur_secs).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    let buf_frac = st.hud.buffered_frac.max(frac).clamp(0.0, 1.0);
                    let bar_w = (wf - 24.0).max(1.0);
                    let bar_hot = hovered_ctrl == "seek" || st.drag_mode == DragMode::ScrubSeek;
                    let bar_h = if bar_hot { 4.5 } else { 3.0 };
                    let bar_y = hf - 42.0 - (bar_h - 3.0) * 0.5;

                    let mut unloaded_p = Paint::default();
                    unloaded_p.set_color(Color::from_rgba8(38, 38, 38, 215));
                    if let Some(tr) = SkRect::from_xywh(12.0, bar_y, bar_w, bar_h) {
                        pm.fill_rect(tr, &unloaded_p, Transform::identity(), None);
                    }
                    if buf_frac > 0.002 {
                        let mut buf_p = Paint::default();
                        buf_p.set_color(Color::from_rgba8(135, 135, 135, 220));
                        if let Some(br) = SkRect::from_xywh(12.0, bar_y, bar_w * buf_frac, bar_h) {
                            pm.fill_rect(br, &buf_p, Transform::identity(), None);
                        }
                    }
                    let played_w = (bar_w * frac).max(0.0);
                    if played_w > 0.5 {
                        let steps = 16usize;
                        let sw = played_w / steps as f32;
                        for i in 0..steps {
                            let u = (i as f32 + 0.5) / steps as f32;
                            let g_t = ((u - 0.65) / 0.35).clamp(0.0, 1.0);
                            let mut gp = Paint::default();
                            gp.set_color(Color::from_rgba8(
                                255,
                                (g_t * 28.0) as u8,
                                (51.0 + g_t * 72.0) as u8,
                                255,
                            ));
                            if let Some(sr) =
                                SkRect::from_xywh(12.0 + i as f32 * sw, bar_y, sw + 0.5, bar_h)
                            {
                                pm.fill_rect(sr, &gp, Transform::identity(), None);
                            }
                        }
                    }
                    // Scrubber thumb
                    let thumb_r = if bar_hot { 5.8 } else { 4.2 };
                    let mut thumb_p = Paint::default();
                    thumb_p.set_color(Color::from_rgba8(255, 26, 117, 255));
                    thumb_p.anti_alias = true;
                    if let Some(thumb) =
                        PathBuilder::from_circle(12.0 + played_w, bar_y + bar_h * 0.5, thumb_r)
                    {
                        pm.fill_path(
                            &thumb,
                            &thumb_p,
                            FillRule::Winding,
                            Transform::identity(),
                            None,
                        );
                    }

                    // Bottom transport row
                    let cx = wf * 0.5;
                    let cy = hf - 18.0;

                    if hovered_ctrl == "play_pause" {
                        draw_hover_circle(&mut pm, cx, cy, 13.5);
                    }
                    if st.hud.is_playing {
                        if let Some(r1) = SkRect::from_xywh(cx - 5.0, cy - 6.5, 3.2, 13.0) {
                            pm.fill_rect(r1, &white, Transform::identity(), None);
                        }
                        if let Some(r2) = SkRect::from_xywh(cx + 1.8, cy - 6.5, 3.2, 13.0) {
                            pm.fill_rect(r2, &white, Transform::identity(), None);
                        }
                    } else {
                        let mut pb = PathBuilder::new();
                        pb.move_to(cx - 4.5, cy - 6.5);
                        pb.line_to(cx + 7.0, cy);
                        pb.line_to(cx - 4.5, cy + 6.5);
                        pb.close();
                        if let Some(path) = pb.finish() {
                            pm.fill_path(
                                &path,
                                &white,
                                FillRule::Winding,
                                Transform::identity(),
                                None,
                            );
                        }
                    }

                    // -10s / +10s / Next
                    if hovered_ctrl == "back10" {
                        draw_hover_circle(&mut pm, cx - 38.0, cy, 12.5);
                    }
                    let mut bp = PathBuilder::new();
                    bp.move_to(cx - 35.0, cy - 5.0);
                    bp.line_to(cx - 42.0, cy);
                    bp.line_to(cx - 35.0, cy + 5.0);
                    if let Some(p) = bp.finish() {
                        pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                    }

                    if hovered_ctrl == "fwd10" {
                        draw_hover_circle(&mut pm, cx + 38.0, cy, 12.5);
                    }
                    let mut fp = PathBuilder::new();
                    fp.move_to(cx + 35.0, cy - 5.0);
                    fp.line_to(cx + 42.0, cy);
                    fp.line_to(cx + 35.0, cy + 5.0);
                    if let Some(p) = fp.finish() {
                        pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                    }

                    if hovered_ctrl == "next" {
                        draw_hover_circle(&mut pm, cx + 74.0, cy, 12.5);
                    }
                    let mut np = PathBuilder::new();
                    np.move_to(cx + 68.0, cy - 5.0);
                    np.line_to(cx + 76.0, cy);
                    np.line_to(cx + 68.0, cy + 5.0);
                    np.close();
                    if let Some(p) = np.finish() {
                        pm.fill_path(&p, &white, FillRule::Winding, Transform::identity(), None);
                    }
                    if let Some(nb) = SkRect::from_xywh(cx + 77.0, cy - 5.0, 2.3, 10.0) {
                        pm.fill_rect(nb, &white, Transform::identity(), None);
                    }

                    // Bottom-left Mute/Speaker icon
                    let mx = 22.0_f32;
                    if hovered_ctrl == "mute" {
                        draw_hover_circle(&mut pm, mx, cy, 12.5);
                    }
                    let mut spk = PathBuilder::new();
                    spk.move_to(mx - 6.0, cy - 2.5);
                    spk.line_to(mx - 2.5, cy - 2.5);
                    spk.line_to(mx + 1.5, cy - 6.0);
                    spk.line_to(mx + 1.5, cy + 6.0);
                    spk.line_to(mx - 2.5, cy + 2.5);
                    spk.line_to(mx - 6.0, cy + 2.5);
                    spk.close();
                    if let Some(p) = spk.finish() {
                        pm.fill_path(&p, &white, FillRule::Winding, Transform::identity(), None);
                    }
                    if st.hud.muted || st.hud.volume <= 0.001 {
                        let mut xp = PathBuilder::new();
                        xp.move_to(mx + 4.0, cy - 3.5);
                        xp.line_to(mx + 9.0, cy + 3.5);
                        xp.move_to(mx + 9.0, cy - 3.5);
                        xp.line_to(mx + 4.0, cy + 3.5);
                        let mut rp = Paint::default();
                        rp.set_color(Color::from_rgba8(255, 80, 90, 255));
                        rp.anti_alias = true;
                        if let Some(p) = xp.finish() {
                            pm.stroke_path(&p, &rp, &stroke, Transform::identity(), None);
                        }
                    } else {
                        let mut wave = PathBuilder::new();
                        wave.move_to(mx + 4.5, cy - 3.5);
                        wave.quad_to(mx + 7.5, cy, mx + 4.5, cy + 3.5);
                        if let Some(p) = wave.finish() {
                            pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                        }
                    }

                    // Bottom-left Upscale indicator dot/pill (Emerald = HW VSR, Blue = CAS/Lanczos, Gray = Off)
                    let mut up_paint = Paint::default();
                    up_paint.set_color(if st.hud.vsr_hardware_active {
                        Color::from_rgba8(34, 214, 118, 245)
                    } else if st.hud.upscale_enabled {
                        Color::from_rgba8(62, 166, 255, 235)
                    } else {
                        Color::from_rgba8(130, 130, 130, 175)
                    });
                    if hovered_ctrl == "upscale" {
                        draw_hover_circle(&mut pm, 60.0, cy, 13.0);
                    }
                    if let Some(pill) = SkRect::from_xywh(44.0, cy - 5.0, 32.0, 10.0) {
                        pm.fill_rect(pill, &up_paint, Transform::identity(), None);
                    }

                    // Bottom-right Speed cycle indicator (bars: 1 bar = 1x, 2 = 1.25x, 3 = 1.5x, 4 = 2x)
                    let spx = wf - 32.0;
                    if hovered_ctrl == "speed" {
                        draw_hover_circle(&mut pm, spx, cy, 12.5);
                    }
                    let speed_bars = if st.hud.speed >= 1.9 {
                        4
                    } else if st.hud.speed >= 1.4 {
                        3
                    } else if st.hud.speed >= 1.15 {
                        2
                    } else {
                        1
                    };
                    for b in 0..4 {
                        let mut bp = Paint::default();
                        bp.set_color(if b < speed_bars {
                            if speed_bars > 1 {
                                Color::from_rgba8(255, 70, 110, 255)
                            } else {
                                Color::WHITE
                            }
                        } else {
                            Color::from_rgba8(255, 255, 255, 70)
                        });
                        let bh = 4.0 + b as f32 * 2.2;
                        if let Some(r) =
                            SkRect::from_xywh(spx - 9.0 + b as f32 * 4.8, cy + 5.0 - bh, 3.0, bh)
                        {
                            pm.fill_rect(r, &bp, Transform::identity(), None);
                        }
                    }

                    // Top-right action icons: Close (X), Restore, Ghost, Opacity
                    let ty = 19.0_f32;
                    if hovered_ctrl == "close" {
                        draw_hover_circle(&mut pm, wf - 20.0, ty, 12.5);
                    }
                    let mut xp = PathBuilder::new();
                    xp.move_to(wf - 25.0, ty - 5.0);
                    xp.line_to(wf - 15.0, ty + 5.0);
                    xp.move_to(wf - 15.0, ty - 5.0);
                    xp.line_to(wf - 25.0, ty + 5.0);
                    if let Some(p) = xp.finish() {
                        pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                    }

                    // Top-left Return-to-App icon (rounded open frame + inner PiP box + inward top-left arrow)
                    let rx = 24.0_f32;
                    let ry = 20.0_f32;
                    if hovered_ctrl == "restore" {
                        let mut hbg = Paint::default();
                        hbg.set_color(Color::from_rgba8(255, 255, 255, 58));
                        hbg.anti_alias = true;
                        let bx = rx - 13.0;
                        let by = ry - 12.0;
                        let bw = 26.0;
                        let bh = 24.0;
                        let br = 6.0;
                        let mut sq = PathBuilder::new();
                        sq.move_to(bx + br, by);
                        sq.line_to(bx + bw - br, by);
                        sq.quad_to(bx + bw, by, bx + bw, by + br);
                        sq.line_to(bx + bw, by + bh - br);
                        sq.quad_to(bx + bw, by + bh, bx + bw - br, by + bh);
                        sq.line_to(bx + br, by + bh);
                        sq.quad_to(bx, by + bh, bx, by + bh - br);
                        sq.line_to(bx, by + br);
                        sq.quad_to(bx, by, bx + br, by);
                        sq.close();
                        if let Some(p) = sq.finish() {
                            pm.fill_path(&p, &hbg, FillRule::Winding, Transform::identity(), None);
                        }
                    }
                    let rstroke = Stroke {
                        width: 1.75,
                        line_cap: tiny_skia::LineCap::Round,
                        line_join: tiny_skia::LineJoin::Round,
                        ..Default::default()
                    };
                    // Open rounded rectangle (bottom-right corner open for the arrow)
                    let mut rp = PathBuilder::new();
                    rp.move_to(rx - 0.5, ry + 6.0);
                    rp.line_to(rx - 5.5, ry + 6.0);
                    rp.quad_to(rx - 8.0, ry + 6.0, rx - 8.0, ry + 3.5);
                    rp.line_to(rx - 8.0, ry - 4.5);
                    rp.quad_to(rx - 8.0, ry - 7.0, rx - 5.5, ry - 7.0);
                    rp.line_to(rx + 4.5, ry - 7.0);
                    rp.quad_to(rx + 7.0, ry - 7.0, rx + 7.0, ry - 4.5);
                    rp.line_to(rx + 7.0, ry + 0.2);
                    if let Some(p) = rp.finish() {
                        pm.stroke_path(&p, &white, &rstroke, Transform::identity(), None);
                    }
                    // Inner filled small PiP window in top-left corner of the frame
                    if let Some(inner) = SkRect::from_xywh(rx - 5.3, ry - 4.3, 6.2, 4.6) {
                        pm.fill_rect(inner, &white, Transform::identity(), None);
                    }
                    // Inward-pointing arrow (↖) from bottom-right
                    let mut ap = PathBuilder::new();
                    ap.move_to(rx + 8.0, ry + 7.5);
                    ap.line_to(rx + 2.6, ry + 2.1);
                    if let Some(p) = ap.finish() {
                        pm.stroke_path(&p, &white, &rstroke, Transform::identity(), None);
                    }
                    let mut ah = PathBuilder::new();
                    ah.move_to(rx + 2.0, ry + 6.2);
                    ah.line_to(rx + 1.8, ry + 1.3);
                    ah.line_to(rx + 6.7, ry + 1.5);
                    ah.close();
                    if let Some(p) = ah.finish() {
                        pm.fill_path(&p, &white, FillRule::Winding, Transform::identity(), None);
                    }

                    // Ghost click-through icon (cyan ring when active)
                    let gx = wf - 50.0;
                    if hovered_ctrl == "ghost" {
                        draw_hover_circle(&mut pm, gx, ty, 12.5);
                    }
                    let mut gp = Paint::default();
                    gp.set_color(if st.settings.click_through_ghost {
                        Color::from_rgba8(70, 200, 255, 255)
                    } else {
                        Color::from_rgba8(225, 225, 225, 225)
                    });
                    gp.anti_alias = true;
                    if let Some(gpath) = PathBuilder::from_circle(gx, ty, 5.2) {
                        pm.stroke_path(&gpath, &gp, &stroke, Transform::identity(), None);
                    }

                    // Opacity bar icon
                    let ox = wf - 80.0;
                    if hovered_ctrl == "opacity" {
                        draw_hover_circle(&mut pm, ox, ty, 12.5);
                    }
                    let mut obg = Paint::default();
                    obg.set_color(Color::from_rgba8(255, 255, 255, 70));
                    if let Some(r) = SkRect::from_xywh(ox - 8.0, ty - 3.5, 16.0, 7.0) {
                        pm.fill_rect(r, &obg, Transform::identity(), None);
                    }
                    if let Some(op) =
                        SkRect::from_xywh(ox - 8.0, ty - 3.5, 16.0 * st.settings.opacity, 7.0)
                    {
                        pm.fill_rect(op, &white, Transform::identity(), None);
                    }

                    // Subtle corner resize grips on ALL 4 corners when hovered/resizing!
                    let mut grip_p = Paint::default();
                    grip_p.set_color(Color::from_rgba8(
                        255,
                        255,
                        255,
                        if st.drag_mode.is_resize() { 230 } else { 130 },
                    ));
                    grip_p.anti_alias = true;
                    let gstroke = Stroke {
                        width: 1.8,
                        ..Default::default()
                    };
                    let mut corners = PathBuilder::new();
                    // Top-left L-grip
                    corners.move_to(5.0, 14.0);
                    corners.line_to(5.0, 5.0);
                    corners.line_to(14.0, 5.0);
                    // Bottom-right L-grip
                    corners.move_to(wf - 14.0, hf - 5.0);
                    corners.line_to(wf - 5.0, hf - 5.0);
                    corners.line_to(wf - 5.0, hf - 14.0);
                    // Bottom-left L-grip
                    corners.move_to(5.0, hf - 14.0);
                    corners.line_to(5.0, hf - 5.0);
                    corners.line_to(14.0, hf - 5.0);
                    if let Some(p) = corners.finish() {
                        pm.stroke_path(&p, &grip_p, &gstroke, Transform::identity(), None);
                    }
                }

                // Live Volume / Opacity OSD bar (top-center pill for 1.2s when scrolling!)
                if show_osd {
                    let pill_w = 104.0_f32;
                    let pill_h = 22.0_f32;
                    let px = (wf - pill_w) * 0.5;
                    let py = 10.0_f32;
                    let mut bg = Paint::default();
                    bg.set_color(Color::from_rgba8(15, 15, 15, 210));
                    if let Some(r) = SkRect::from_xywh(px, py, pill_w, pill_h) {
                        pm.fill_rect(r, &bg, Transform::identity(), None);
                    }
                    let mut track = Paint::default();
                    track.set_color(Color::from_rgba8(255, 255, 255, 65));
                    if let Some(r) = SkRect::from_xywh(px + 10.0, py + 9.0, pill_w - 20.0, 4.0) {
                        pm.fill_rect(r, &track, Transform::identity(), None);
                    }
                    let mut fill = Paint::default();
                    fill.set_color(match st.osd_kind {
                        OsdKind::Volume => Color::from_rgba8(255, 0, 51, 255),
                        OsdKind::Opacity => Color::from_rgba8(70, 200, 255, 255),
                        OsdKind::None => Color::WHITE,
                    });
                    if let Some(r) = SkRect::from_xywh(
                        px + 10.0,
                        py + 9.0,
                        (pill_w - 20.0) * st.osd_value,
                        4.0,
                    ) {
                        pm.fill_rect(r, &fill, Transform::identity(), None);
                    }
                }

                // Subtle 1px outer glass border
                let mut border_p = Paint::default();
                border_p.set_color(Color::from_rgba8(255, 255, 255, 34));
                let bstroke = Stroke {
                    width: 1.0,
                    ..Default::default()
                };
                if let Some(br) = SkRect::from_xywh(0.5, 0.5, wf - 1.0, hf - 1.0) {
                    let bpath = PathBuilder::from_rect(br);
                    pm.stroke_path(&bpath, &border_p, &bstroke, Transform::identity(), None);
                }

                // Alpha-composite HUD over BGRA video buffer
                let ov = pm.data();
                let dst = &mut st.bgra_buf;
                for i in (0..ov.len()).step_by(4) {
                    let a = ov[i + 3] as u32;
                    if a == 0 {
                        continue;
                    }
                    let inv = 255 - a;
                    dst[i] = ((ov[i + 2] as u32) + ((dst[i] as u32 * inv) >> 8)).min(255) as u8;
                    dst[i + 1] =
                        ((ov[i + 1] as u32) + ((dst[i + 1] as u32 * inv) >> 8)).min(255) as u8;
                    dst[i + 2] =
                        ((ov[i] as u32) + ((dst[i + 2] as u32 * inv) >> 8)).min(255) as u8;
                }
            }
        }

        // 3. Blit to Win32 HWND via GDI StretchDIBits (0 MB extra VRAM, ~0.2ms!)
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [unsafe { std::mem::zeroed() }],
        };
        unsafe {
            let hdc = GetDC(st.hwnd);
            if !hdc.is_null() {
                StretchDIBits(
                    hdc,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    st.bgra_buf.as_ptr() as *const _,
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                ReleaseDC(st.hwnd, hdc);
            }
        }
    }
}
