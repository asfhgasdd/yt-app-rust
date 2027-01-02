#![allow(dead_code)]
//! Best-in-class Gaming-Safe Picture-in-Picture (PiP) Floating Window (`Win32` + `tiny-skia`).
//!
//! Features:
//! - Borderless rounded-corner `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` window
//!   that **never steals focus from games**.
//! - **Click-Through Ghost Mode (`Alt+G` or button):** sets `WS_EX_TRANSPARENT` + custom opacity
//!   so mouse clicks pass straight through to your game, plus optional **Auto-Dodge** that jumps
//!   to the opposite screen corner if your cursor hovers over it while gaming!
//! - **Magnetic Corner & Screen-Edge Snapping** across multi-monitor setups (respects taskbar).
//! - **Aspect-locked smooth resizing** (bottom-right handle or `Ctrl + Scroll`), **Scroll-wheel volume**,
//!   and **PiP-size reporting** (`PipEvent::Resized`) for automatic PiP-size-relative resolution selection!
//! - **Auto-hiding YouTube-style Mini-HUD:** Play/Pause, `-10s`, `+10s`, Next, interactive red seek bar,
//!   Opacity cycle, Ghost toggle, Upscale toggle, Back-to-App, and Close!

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
    pub upscale_enabled: bool,
    pub vsr_hardware_active: bool,
    pub gaming_mode: bool,
}

#[derive(Debug, Clone)]
pub enum PipEvent {
    TogglePlayPause,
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
        self.ghost_active.store(settings.click_through_ghost, Ordering::SeqCst);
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
        let _ = self.cmd_tx.send(PipCmd::SetOpacity(opacity.clamp(0.25, 1.0)));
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
        GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, IDC_SIZENWSE, LWA_ALPHA, MSG,
        PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
        SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_POPUP,
    };

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        None,
        Move,
        ResizeBR,
        ScrubSeek,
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
        drag_start_cursor: (i32, i32),
        drag_start_rect: RECT,
        last_paint_seq: u64,
        dirty: bool,
        last_dodge: Instant,
        /// Reusable BGRA canvas buffer for flicker-free GDI `StretchDIBits`
        bgra_buf: Vec<u8>,
        buf_w: usize,
        buf_h: usize,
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
                return (mi.rcWork, disp_h);
            }
            (
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                },
                1080,
            )
        }
    }

    fn snap_rect_to_edges(r: &mut RECT, work: RECT, margin: i32) {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let snap_thresh = 42;

        // Horizontal edge snap
        if (r.left - (work.left + margin)).abs() < snap_thresh {
            r.left = work.left + margin;
        } else if ((work.right - margin) - r.right).abs() < snap_thresh {
            r.left = work.right - margin - w;
        }
        // Vertical edge snap
        if (r.top - (work.top + margin)).abs() < snap_thresh {
            r.top = work.top + margin;
        } else if ((work.bottom - margin) - r.bottom).abs() < snap_thresh {
            r.top = work.bottom - margin - h;
        }

        // Clamp strictly inside work area
        r.left = r.left.clamp(work.left + 4, (work.right - w - 4).max(work.left + 4));
        r.top = r.top.clamp(work.top + 4, (work.bottom - h - 4).max(work.top + 4));
        r.right = r.left + w;
        r.bottom = r.top + h;
    }

    fn apply_ghost_and_opacity(st: &PipWinState) {
        unsafe {
            let base_ex = (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED) as i32;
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
    fn hit_test_control(w: i32, h: i32, x: i32, y: i32) -> &'static str {
        // Bottom-right resize triangle
        if x >= w - 22 && y >= h - 22 {
            return "resize_br";
        }
        // Top-right buttons (Close, Restore, Ghost, Opacity)
        if y <= 36 {
            if x >= w - 34 { return "close"; }
            if x >= w - 66 { return "restore"; }
            if x >= w - 98 { return "ghost"; }
            if x >= w - 130 { return "opacity"; }
        }
        // Bottom seek bar (thin interactive track right above bottom buttons)
        if y >= h - 46 && y <= h - 32 && x >= 12 && x <= w - 12 {
            return "seek";
        }
        // Bottom transport buttons
        if y > h - 34 {
            let cx = w / 2;
            if (x - cx).abs() <= 18 { return "play_pause"; }
            if (x - (cx - 42)).abs() <= 16 { return "back10"; }
            if (x - (cx + 42)).abs() <= 16 { return "fwd10"; }
            if (x - (cx + 80)).abs() <= 16 { return "next"; }
            if x <= 74 { return "upscale"; }
        }
        "drag"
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
            // Use try_borrow_mut() so synchronous Win32 notifications (WM_WINDOWPOSCHANGING,
            // WM_SHOWWINDOW, WM_SIZE, etc.) dispatched during SetWindowPos/ShowWindow NEVER
            // panic with RefCell BorrowError and kill the PiP worker thread!
            let Ok(mut borrow) = cell.try_borrow_mut() else {
                return;
            };
            let Some(st) = borrow.as_mut() else {
                return;
            };
            let mut wr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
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
                    let cursor_id = if st.drag_mode == DragMode::Move {
                        IDC_SIZEALL
                    } else if st.drag_mode == DragMode::ResizeBR || hit == "resize_br" {
                        IDC_SIZENWSE
                    } else if hit != "drag" {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    };
                    let hcur = LoadCursorW(std::ptr::null_mut(), cursor_id);
                    if !hcur.is_null() {
                        SetCursor(hcur);
                    }
                    handled = true;
                }
                WM_LBUTTONDBLCLK => {
                    let _ = st.evt_tx.send(PipEvent::RestoreMain);
                    handled = true;
                }
                WM_LBUTTONDOWN => {
                    let hit = hit_test_control(w, h, lx, ly);
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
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
                            st.ghost_flag.store(st.settings.click_through_ghost, Ordering::SeqCst);
                            apply_ghost_and_opacity(st);
                            let _ = st.evt_tx.send(PipEvent::ToggleGhost(st.settings.click_through_ghost));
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
                            let _ = st.evt_tx.send(PipEvent::OpacityChanged(next));
                            st.dirty = true;
                        }
                        "play_pause" => {
                            let _ = st.evt_tx.send(PipEvent::TogglePlayPause);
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
                                let _ = st.evt_tx.send(PipEvent::SeekTo(frac * st.hud.dur_secs));
                            }
                        }
                        "resize_br" => {
                            st.drag_mode = DragMode::ResizeBR;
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
                        match st.drag_mode {
                            DragMode::Move => {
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
                            DragMode::ResizeBR => {
                                let start_w = st.drag_start_rect.right - st.drag_start_rect.left;
                                let new_w = (start_w + dx).clamp(260, 1280);
                                let new_h = ((new_w as f32 * 9.0 / 16.0).round() as i32).max(146);
                                SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.drag_start_rect.left,
                                    st.drag_start_rect.top,
                                    new_w,
                                    new_h,
                                    SWP_NOACTIVATE | SWP_NOMOVE,
                                );
                                st.settings.width = new_w;
                                st.settings.height = new_h;
                                st.dirty = true;
                            }
                            DragMode::ScrubSeek => {
                                let frac = ((lx - 12) as f64 / (w - 24).max(1) as f64).clamp(0.0, 1.0);
                                if st.hud.dur_secs > 0.5 {
                                    let _ = st.evt_tx.send(PipEvent::SeekTo(frac * st.hud.dur_secs));
                                }
                            }
                            DragMode::None => {}
                        }
                    }
                    handled = true;
                }
                WM_LBUTTONUP => {
                    if st.drag_mode != DragMode::None {
                        let was_move_or_resize =
                            matches!(st.drag_mode, DragMode::Move | DragMode::ResizeBR);
                        st.drag_mode = DragMode::None;
                        ReleaseCapture();
                        if was_move_or_resize {
                            let mut cur = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                            GetWindowRect(hwnd, &mut cur);
                            if st.settings.magnetic_snap {
                                let (work, _) = monitor_work_area(hwnd);
                                snap_rect_to_edges(&mut cur, work, st.settings.snap_margin_px);
                                SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    cur.left,
                                    cur.top,
                                    cur.right - cur.left,
                                    cur.bottom - cur.top,
                                    SWP_NOACTIVATE,
                                );
                            }
                            st.settings.pos_x = Some(cur.left);
                            st.settings.pos_y = Some(cur.top);
                            st.settings.width = cur.right - cur.left;
                            st.settings.height = cur.bottom - cur.top;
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
                    if ctrl_down {
                        // Ctrl + Scroll: smooth aspect-locked PiP resize!
                        let step = if delta > 0 { 48 } else { -48 };
                        let new_w = (w + step).clamp(260, 1280);
                        let new_h = ((new_w as f32 * 9.0 / 16.0).round() as i32).max(146);
                        let mut cur = wr;
                        cur.left = (cur.right - new_w).max(0);
                        cur.top = (cur.bottom - new_h).max(0);
                        cur.right = cur.left + new_w;
                        cur.bottom = cur.top + new_h;
                        SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            cur.left,
                            cur.top,
                            new_w,
                            new_h,
                            SWP_NOACTIVATE,
                        );
                        st.settings.width = new_w;
                        st.settings.height = new_h;
                        st.dirty = true;
                        emit_resize_event(st);
                    } else {
                        // Scroll wheel: smooth volume control (+/- 5%)
                        let dv = if delta > 0 { 0.05 } else { -0.05 };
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
                drag_start_cursor: (0, 0),
                drag_start_rect: RECT { left: 0, top: 0, right: 480, bottom: 270 },
                last_paint_seq: 0,
                dirty: true,
                last_dodge: Instant::now() - Duration::from_secs(5),
                bgra_buf: Vec::new(),
                buf_w: 0,
                buf_h: 0,
            });
        });

        let mut running = true;
        while running {
            // Drain all pending commands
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
                                let w = st.settings.width.clamp(260, 1280);
                                let h = st.settings.height.clamp(146, 720);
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
                        // Execute Win32 window visibility/position calls OUTSIDE the RefCell borrow!
                        if let Some((r, ghost, opacity)) = open_geom {
                            unsafe {
                                let base_ex = (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED) as i32;
                                let ex = if ghost { base_ex | (WS_EX_TRANSPARENT as i32) } else { base_ex };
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
                                st.dirty = true;
                            }
                        });
                    }
                    PipCmd::SetSize(nw, nh) => {
                        PIP_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                let (work, _) = monitor_work_area(hwnd);
                                let mut cur = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                                unsafe { GetWindowRect(hwnd, &mut cur); }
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

            // Check cursor hover + Ghost Auto-Dodge + paint latest frame + Mini-HUD!
            let mut slept_idle = true;
            PIP_STATE.with(|cell| {
                let mut borrow = cell.borrow_mut();
                let Some(st) = borrow.as_mut() else { return };
                if !st.visible {
                    return;
                }
                slept_idle = false;

                let mut wr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    GetWindowRect(hwnd, &mut wr);
                    GetCursorPos(&mut pt);
                }
                let inside = pt.x >= wr.left && pt.x <= wr.right && pt.y >= wr.top && pt.y <= wr.bottom;

                // SMART GAMING GHOST AUTO-DODGE:
                // When in Click-Through Ghost Mode + Auto-Dodge enabled, if your cursor enters the
                // PiP box (e.g. clicking a minimap or HUD button in a game!), smoothly hop to the
                // opposite horizontal corner so it NEVER gets in your way!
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

    /// Blit video frame + crisp `tiny-skia` vector Mini-HUD directly to the PiP window via GDI!
    fn paint_pip_window(st: &mut PipWinState, w: usize, h: usize) {
        if st.buf_w != w || st.buf_h != h {
            st.bgra_buf.resize(w * h * 4, 0);
            st.buf_w = w;
            st.buf_h = h;
        }

        // 1. Scale latest video frame into BGRA buffer (fast nearest/box mapping; GPU already scaled to PiP size!)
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
            st.bgra_buf.fill(16);
        }

        // 2. Draw crisp YouTube-style Mini-HUD overlay when hovered or paused
        let show_hud = st.hovered || !st.hud.is_playing || st.drag_mode != DragMode::None;
        if show_hud && w >= 120 && h >= 80 {
            if let Some(mut pm) = Pixmap::new(w as u32, h as u32) {
                let wf = w as f32;
                let hf = h as f32;

                // Top & bottom translucent scrims
                let mut scrim = Paint::default();
                scrim.set_color(Color::from_rgba8(0, 0, 0, 155));
                if let Some(top_r) = SkRect::from_xywh(0.0, 0.0, wf, 34.0) {
                    pm.fill_rect(top_r, &scrim, Transform::identity(), None);
                }
                if let Some(bot_r) = SkRect::from_xywh(0.0, hf - 48.0, wf, 48.0) {
                    pm.fill_rect(bot_r, &scrim, Transform::identity(), None);
                }

                // Bottom interactive red seek track
                let frac = if st.hud.dur_secs > 0.1 {
                    (st.hud.pos_secs / st.hud.dur_secs).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let bar_w = (wf - 24.0).max(1.0);
                let mut track_p = Paint::default();
                track_p.set_color(Color::from_rgba8(255, 255, 255, 75));
                if let Some(tr) = SkRect::from_xywh(12.0, hf - 40.0, bar_w, 3.0) {
                    pm.fill_rect(tr, &track_p, Transform::identity(), None);
                }
                let mut red_p = Paint::default();
                red_p.set_color(Color::from_rgba8(255, 0, 51, 255));
                if let Some(fr) = SkRect::from_xywh(12.0, hf - 40.0, (bar_w * frac).max(1.0), 3.0) {
                    pm.fill_rect(fr, &red_p, Transform::identity(), None);
                }
                // Crisp circular red scrubber thumb on PiP seek bar!
                if let Some(thumb) = PathBuilder::from_circle(12.0 + bar_w * frac, hf - 38.5, 4.5) {
                    pm.fill_path(&thumb, &red_p, FillRule::Winding, Transform::identity(), None);
                }

                // Center Play/Pause glyph
                let mut white = Paint::default();
                white.set_color(Color::WHITE);
                white.anti_alias = true;
                let cx = wf * 0.5;
                let cy = hf - 18.0;
                if st.hud.is_playing {
                    if let Some(r1) = SkRect::from_xywh(cx - 5.5, cy - 7.0, 3.5, 14.0) {
                        pm.fill_rect(r1, &white, Transform::identity(), None);
                    }
                    if let Some(r2) = SkRect::from_xywh(cx + 2.0, cy - 7.0, 3.5, 14.0) {
                        pm.fill_rect(r2, &white, Transform::identity(), None);
                    }
                } else {
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx - 5.0, cy - 7.0);
                    pb.line_to(cx + 7.5, cy);
                    pb.line_to(cx - 5.0, cy + 7.0);
                    pb.close();
                    if let Some(path) = pb.finish() {
                        pm.fill_path(&path, &white, FillRule::Winding, Transform::identity(), None);
                    }
                }

                // -10s / +10s / Next chevrons
                let stroke = Stroke { width: 2.0, ..Default::default() };
                // Back chevron
                let mut bp = PathBuilder::new();
                bp.move_to(cx - 38.0, cy - 5.0);
                bp.line_to(cx - 45.0, cy);
                bp.line_to(cx - 38.0, cy + 5.0);
                if let Some(p) = bp.finish() {
                    pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                }
                // Forward chevron
                let mut fp = PathBuilder::new();
                fp.move_to(cx + 38.0, cy - 5.0);
                fp.line_to(cx + 45.0, cy);
                fp.line_to(cx + 38.0, cy + 5.0);
                if let Some(p) = fp.finish() {
                    pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                }
                // Next track bar + triangle
                let mut np = PathBuilder::new();
                np.move_to(cx + 73.0, cy - 5.5);
                np.line_to(cx + 81.0, cy);
                np.line_to(cx + 73.0, cy + 5.5);
                np.close();
                if let Some(p) = np.finish() {
                    pm.fill_path(&p, &white, FillRule::Winding, Transform::identity(), None);
                }
                if let Some(nb) = SkRect::from_xywh(cx + 82.0, cy - 5.5, 2.5, 11.0) {
                    pm.fill_rect(nb, &white, Transform::identity(), None);
                }

                // Bottom-left Upscale indicator pill (Bright Emerald = HW VSR active, Teal = CAS/Lanczos active, Gray = OFF)
                let mut up_paint = Paint::default();
                up_paint.set_color(if st.hud.vsr_hardware_active {
                    Color::from_rgba8(34, 214, 118, 245)
                } else if st.hud.upscale_enabled {
                    Color::from_rgba8(62, 166, 255, 235)
                } else {
                    Color::from_rgba8(120, 120, 120, 165)
                });
                if let Some(pill) = SkRect::from_xywh(14.0, cy - 6.0, 46.0, 12.0) {
                    pm.fill_rect(pill, &up_paint, Transform::identity(), None);
                }

                // Top-right icons: Close (X), Restore (box), Ghost (circle), Opacity (half circle)
                let ty = 17.0_f32;
                // Close X
                let mut xp = PathBuilder::new();
                xp.move_to(wf - 22.0, ty - 5.0);
                xp.line_to(wf - 12.0, ty + 5.0);
                xp.move_to(wf - 12.0, ty - 5.0);
                xp.line_to(wf - 22.0, ty + 5.0);
                if let Some(p) = xp.finish() {
                    pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                }
                // Restore main window box
                let mut rp = PathBuilder::new();
                rp.move_to(wf - 54.0, ty - 5.0);
                rp.line_to(wf - 42.0, ty - 5.0);
                rp.line_to(wf - 42.0, ty + 5.0);
                rp.line_to(wf - 54.0, ty + 5.0);
                rp.close();
                if let Some(p) = rp.finish() {
                    pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
                }
                // Ghost click-through icon (cyan when active)
                let mut gp = Paint::default();
                gp.set_color(if st.settings.click_through_ghost {
                    Color::from_rgba8(70, 200, 255, 255)
                } else {
                    Color::from_rgba8(220, 220, 220, 220)
                });
                gp.anti_alias = true;
                if let Some(gpath) = PathBuilder::from_circle(wf - 80.0, ty, 5.5) {
                    pm.stroke_path(&gpath, &gp, &stroke, Transform::identity(), None);
                }
                // Opacity indicator bar
                if let Some(op) = SkRect::from_xywh(wf - 118.0, ty - 4.0, 16.0 * st.settings.opacity, 8.0) {
                    pm.fill_rect(op, &white, Transform::identity(), None);
                }

                // Bottom-right diagonal resize grip
                let mut rg = PathBuilder::new();
                rg.move_to(wf - 6.0, hf - 14.0);
                rg.line_to(wf - 14.0, hf - 6.0);
                rg.move_to(wf - 6.0, hf - 9.0);
                rg.line_to(wf - 9.0, hf - 6.0);
                if let Some(p) = rg.finish() {
                    pm.stroke_path(&p, &white, &stroke, Transform::identity(), None);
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
                    // tiny-skia stores premultiplied RGBA
                    dst[i] = ((ov[i + 2] as u32) + ((dst[i] as u32 * inv) >> 8)).min(255) as u8;
                    dst[i + 1] = ((ov[i + 1] as u32) + ((dst[i + 1] as u32 * inv) >> 8)).min(255) as u8;
                    dst[i + 2] = ((ov[i] as u32) + ((dst[i + 2] as u32 * inv) >> 8)).min(255) as u8;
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
