pub mod icons;
pub mod studio;
pub mod theme;
pub mod views;

use crate::audio::{AudioEngine, AudioEvent, AudioSourceSpec};
use crate::config::{
    clear_credentials, default_keybinds, load_credentials, save_credentials, AppSettings,
    KeybindAction, StoredCredentials,
};
use crate::discord_rpc::{DiscordRpcManager, PresenceUpdate};
use crate::hardware::{detect_active_game, ActiveDecodePlan, HardwareProfile};
use crate::hotkeys::{winit_key_to_combo, GlobalHotkeyManager};
use crate::images::ImageCache;
use crate::model::{
    format_duration, AccountInfo, ChannelInfo, ChannelTabKind, FeedChip, HomeFeed,
    LiveChatMessage, LiveStudioState, PlaylistPageData, ResolvedStream, SearchFilter,
    SearchResults, SearchSuggestions, SubscriptionChannel, UploadDraft, UploadStep, VideoComment,
    VideoItem, VideoQuality, VideoStreamBundle, WatchPageData,
};
use crate::offline::{OfflineEvent, OfflineManager};
use crate::pip::{PipEvent, PipHudState, PipManager};
use crate::render::software::SoftwareRasterizer;
use crate::tray::{TrayEvent, TrayManager};
use crate::ui::icons::{draw_youtube_logo, icon_button, Icon};
use crate::ui::theme::{
    apply_hover_pointer_cursor, configure_egui, draw_avatar_circle, BG_CANVAS, BG_SEARCH,
    BG_SEARCH_BTN, BG_SIDEBAR, BG_SURFACE, BORDER_SUBTLE, GREEN_ACTIVE, GREEN_OK, TEXT_PRIMARY,
};
use crate::ui::views::{
    render_channel, render_downloads, render_explore_page, render_history_page, render_home,
    render_miniplayer, render_playlist_collection_page, render_playlist_page, render_search,
    render_settings, render_shorts, render_subscriptions_page, render_video_player_box,
    render_watch, sidebar_item, yt_popup_menu_row, NavPage, PlayerMenuPage, SettingsTab, UiIntent,
    ViewCtx,
};
use crate::video::VideoEngine;
use crate::youtube::auth::AuthSession;
use crate::youtube::browser_login::run_interactive_google_login;
use crate::youtube::YouTubeClient;
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{pos2, vec2, Color32, CornerRadius, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

enum AsyncMsg {
    HomeLoaded(Result<HomeFeed, String>),
    HomeMoreLoaded {
        prev_token: String,
        result: Result<HomeFeed, String>,
    },
    FeedLoaded {
        page: NavPage,
        result: Result<HomeFeed, String>,
    },
    HistoryLoaded {
        result: Result<(HomeFeed, std::collections::HashMap<String, String>), String>,
    },
    SubscriptionsListLoaded(Vec<SubscriptionChannel>),
    SearchLoaded(Result<SearchResults, String>),
    SearchMoreLoaded(Result<SearchResults, String>),
    SearchSuggestLoaded(SearchSuggestions),
    WatchLoaded {
        video_id: String,
        result: Result<WatchPageData, String>,
    },
    ChannelLoaded(Result<ChannelInfo, String>),
    ChannelTabLoaded {
        channel_id: String,
        kind: ChannelTabKind,
        result: Result<ChannelInfo, String>,
    },
    ChannelSearchLoaded {
        channel_id: String,
        result: Result<Vec<VideoItem>, String>,
    },
    ChannelSortLoaded {
        channel_id: String,
        label: String,
        result: Result<HomeFeed, String>,
    },
    PlaylistLoaded(Result<PlaylistPageData, String>),
    ShortsLoaded(Result<Vec<VideoItem>, String>),
    ShortsMoreLoaded(Result<Vec<VideoItem>, String>),
    MediaResolved {
        req_id: u64,
        video: VideoItem,
        resume_secs: Option<f64>,
        result: Result<(ResolvedStream, VideoStreamBundle), String>,
    },
    MediaPrefetched {
        video_id: String,
        result: Result<(ResolvedStream, VideoStreamBundle), String>,
    },
    DownloadResolved {
        video: VideoItem,
        result: Result<(ResolvedStream, VideoStreamBundle), String>,
    },
    AuthVerified {
        cookie_header: String,
        auth_user: u8,
        result: Result<AccountInfo, String>,
    },
    CommentPosted {
        video_id: String,
        text: String,
        result: Result<(), String>,
    },
    CommentReplyPosted {
        video_id: String,
        comment_idx: usize,
        text: String,
        result: Result<(), String>,
    },
    CommentRepliesLoaded {
        video_id: String,
        comment_idx: usize,
        result: Result<Vec<VideoComment>, String>,
    },
    LiveChatPolled {
        video_id: String,
        result: Result<(Option<String>, Option<String>, Vec<LiveChatMessage>), String>,
    },
    LiveChatSent {
        is_studio: bool,
        text: String,
        result: Result<(), String>,
    },
    UploadProgress {
        progress: f32,
        status: String,
    },
    UploadFinished(Result<String, String>),
    LiveStudioFetched(Result<(String, String, String), String>),
}

pub fn run_app(rt: tokio::runtime::Runtime, hw: HardwareProfile) {
    let event_loop = EventLoop::new().expect("Failed creating event loop");
    let mut app = YtApp::new(rt, hw);
    let _ = event_loop.run_app(&mut app);
}

struct YtApp {
    rt: tokio::runtime::Runtime,
    hw: HardwareProfile,
    active_plan: ActiveDecodePlan,
    is_gaming: bool,
    last_game_check: Instant,

    window: Option<Arc<Window>>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    egui_ctx: egui::Context,
    egui_winit: Option<egui_winit::State>,
    rasterizer: SoftwareRasterizer,

    // Core subsystems
    settings: AppSettings,
    yt: YouTubeClient,
    audio: AudioEngine,
    video: VideoEngine,
    pip: PipManager,
    offline: OfflineManager,
    images: ImageCache,
    hotkeys: GlobalHotkeyManager,
    tray: TrayManager,
    discord: DiscordRpcManager,

    async_tx: Sender<AsyncMsg>,
    async_rx: Receiver<AsyncMsg>,

    // Playback state
    current_video: Option<VideoItem>,
    current_generation: u64,
    media_req_counter: u64,
    video_loading: bool,
    /// Synchronized A/V startup gate: holds audio paused until GPU video decoder produces frame #1.
    awaiting_video_first_frame: Option<Instant>,
    video_bundle: Option<VideoStreamBundle>,
    active_playlist_queue: Vec<VideoItem>,
    active_playlist_index: usize,
    last_auto_height: u32,
    last_pip_size: (u32, u32, u32), // (pip_w, pip_h, display_h)
    last_pip_hud_sync: Instant,
    fullscreen: bool,
    fullscreen_was_max: bool,
    hold_2x_active: bool,

    // Navigation & UI state
    active_page: NavPage,
    nav_history: Vec<NavPage>,
    sidebar_collapsed: bool,
    sidebar_you_expanded: bool,
    sidebar_subs_expanded: bool,
    watch_drawer_open: bool,
    account_menu_open: bool,
    player_menu_open: bool,
    player_menu_page: PlayerMenuPage,
    watch_desc_expanded: bool,
    comment_sort_newest: bool,
    player_osd: Option<(String, Instant)>,
    shorts_scroll_accum: f32,
    share_modal: Option<(VideoItem, bool)>, // (video, include_timestamp)
    status_toast: Option<(String, Instant)>,

    // Feed caches
    home_loading: bool,
    home_loading_more: bool,
    home_chips: Vec<FeedChip>,
    home_videos: Vec<VideoItem>,
    home_shorts: Vec<VideoItem>,
    home_shorts_offset: usize,
    home_continuation: Option<String>,
    selected_home_chip: Option<String>,

    feed_loading: bool,
    feed_videos: Vec<VideoItem>,
    history_remove_tokens: std::collections::HashMap<String, String>,
    subscriptions_list: Vec<SubscriptionChannel>,
    shorts_loading: bool,
    shorts_loading_more: bool,
    shorts_batch: usize,
    shorts_index: usize,
    shorts_comments_open: bool,
    last_shorts_step: Instant,
    shorts_slide_started: Option<Instant>,
    shorts_slide_dir: i32,
    shorts_prev_thumb_url: Option<String>,

    search_input: String,
    search_filter: SearchFilter,
    search_loading: bool,
    search_loading_more: bool,
    search_results: Option<SearchResults>,
    search_dropdown_open: bool,
    search_suggestions: SearchSuggestions,
    pending_suggest: Option<(String, Instant)>,
    focus_search_next: bool,

    watch_loading: bool,
    watch_data: Option<WatchPageData>,
    watch_cache: std::collections::HashMap<String, WatchPageData>,
    media_cache: std::collections::HashMap<String, (ResolvedStream, VideoStreamBundle, Instant)>,
    media_prefetching: std::collections::HashSet<String>,
    hover_prefetch: Option<(String, Instant)>,
    selected_related_chip: Option<String>,
    comment_draft: String,
    comment_focused: bool,
    reply_target_idx: Option<usize>,
    reply_draft: String,
    watch_live_chat: Vec<LiveChatMessage>,
    watch_live_chat_draft: String,
    last_live_chat_poll: Instant,
    live_chat_polling: bool,
    create_menu_open: bool,
    upload_draft: UploadDraft,
    live_studio: LiveStudioState,

    channel_loading: bool,
    channel_info: Option<ChannelInfo>,
    channel_search_open: bool,
    channel_search_query: String,
    channel_about_open: bool,

    playlist_loading: bool,
    playlist_data: Option<PlaylistPageData>,

    settings_tab: SettingsTab,
    download_dir_draft: String,
    auth_busy: bool,
    login_cancel: Option<Arc<AtomicBool>>,
    auth_status: Option<(bool, String)>,

    // Input & frame pacing
    modifiers: ModifiersState,
    recording_keybind: Option<KeybindAction>,
    window_visible: bool,
    last_surface_size: (u32, u32),
    last_resized_surface: (u32, u32),
    needs_repaint: bool,
    next_egui_repaint: Option<Instant>,
    last_render: Instant,
    last_interaction: Instant,
    display_frame_interval: Duration,
    should_exit: bool,
}

impl YtApp {
    fn new(rt: tokio::runtime::Runtime, hw: HardwareProfile) -> Self {
        let mut settings = AppSettings::load();
        let yt = YouTubeClient::new();
        if let Some(creds) = load_credentials() {
            if let Ok(sess) = AuthSession::parse(&creds.cookie_header, creds.auth_user_index) {
                yt.set_auth(Some(sess));
            }
        } else {
            settings.account_info = None;
        }

        let is_gaming = detect_active_game();
        let active_plan = hw.select_decode_plan(
            settings.decode_mode,
            settings.upscale_mode,
            settings.hdr_mode,
            settings.gaming_auto_optimize,
            is_gaming,
        );

        let handle = rt.handle().clone();
        let audio = AudioEngine::new(
            yt.http_client().clone(),
            handle.clone(),
            settings.volume,
            settings.muted,
            settings.normalize_loudness,
        );
        audio.set_playback_speed(settings.playback_speed);
        let video = VideoEngine::new(yt.http_client().clone(), handle.clone(), hw.clone());
        video.set_processing_options(
            active_plan.effective_upscale,
            settings.vsr_strength,
            settings.cas_sharpness,
            active_plan.effective_hdr,
        );
        let pip = PipManager::new(hw.clone());
        let offline = OfflineManager::new(settings.download_dir.clone());
        let images = ImageCache::new(
            yt.http_client().clone(),
            handle,
            settings.max_thumbnail_cache_mb,
        );
        let mut hotkeys = GlobalHotkeyManager::new();
        hotkeys.apply(settings.global_keybinds_enabled, &settings.keybinds);
        let tray = TrayManager::new();
        let discord = DiscordRpcManager::new(
            settings.discord_rpc_enabled,
            settings.discord_rpc_client_id.clone(),
        );

        let egui_ctx = egui::Context::default();
        configure_egui(&egui_ctx);
        let (async_tx, async_rx) = unbounded();
        let download_dir_draft = settings.download_dir.to_string_lossy().to_string();

        let mut app = Self {
            rt,
            hw,
            active_plan,
            is_gaming,
            last_game_check: Instant::now(),
            window: None,
            surface: None,
            egui_ctx,
            egui_winit: None,
            rasterizer: SoftwareRasterizer::new(),
            settings,
            yt,
            audio,
            video,
            pip,
            offline,
            images,
            hotkeys,
            tray,
            discord,
            async_tx,
            async_rx,
            current_video: None,
            current_generation: 0,
            media_req_counter: 0,
            video_loading: false,
            awaiting_video_first_frame: None,
            video_bundle: None,
            active_playlist_queue: Vec::new(),
            active_playlist_index: 0,
            last_auto_height: 1080,
            last_pip_size: (480, 270, 1080),
            last_pip_hud_sync: Instant::now(),
            fullscreen: false,
            fullscreen_was_max: false,
            hold_2x_active: false,
            active_page: NavPage::Home,
            nav_history: Vec::new(),
            sidebar_collapsed: false,
            sidebar_you_expanded: true,
            sidebar_subs_expanded: false,
            watch_drawer_open: false,
            account_menu_open: false,
            player_menu_open: false,
            player_menu_page: PlayerMenuPage::Root,
            watch_desc_expanded: false,
            comment_sort_newest: false,
            player_osd: None,
            shorts_scroll_accum: 0.0,
            share_modal: None,
            status_toast: None,
            home_loading: false,
            home_loading_more: false,
            home_chips: Vec::new(),
            home_videos: Vec::new(),
            home_shorts: Vec::new(),
            home_shorts_offset: 0,
            home_continuation: None,
            selected_home_chip: None,
            feed_loading: false,
            feed_videos: Vec::new(),
            history_remove_tokens: std::collections::HashMap::new(),
            subscriptions_list: Vec::new(),
            shorts_loading: false,
            shorts_loading_more: false,
            shorts_batch: 0,
            shorts_index: 0,
            shorts_comments_open: false,
            last_shorts_step: Instant::now() - Duration::from_secs(2),
            shorts_slide_started: None,
            shorts_slide_dir: 1,
            shorts_prev_thumb_url: None,
            search_input: String::new(),
            search_filter: SearchFilter::All,
            search_loading: false,
            search_loading_more: false,
            search_results: None,
            search_dropdown_open: false,
            search_suggestions: SearchSuggestions::default(),
            pending_suggest: None,
            focus_search_next: false,
            watch_loading: false,
            watch_data: None,
            watch_cache: std::collections::HashMap::new(),
            media_cache: std::collections::HashMap::new(),
            media_prefetching: std::collections::HashSet::new(),
            hover_prefetch: None,
            selected_related_chip: None,
            comment_draft: String::new(),
            comment_focused: false,
            reply_target_idx: None,
            reply_draft: String::new(),
            watch_live_chat: Vec::new(),
            watch_live_chat_draft: String::new(),
            last_live_chat_poll: Instant::now() - Duration::from_secs(10),
            live_chat_polling: false,
            create_menu_open: false,
            upload_draft: UploadDraft::default(),
            live_studio: LiveStudioState::default(),
            channel_loading: false,
            channel_info: None,
            channel_search_open: false,
            channel_search_query: String::new(),
            channel_about_open: false,
            playlist_loading: false,
            playlist_data: None,
            settings_tab: SettingsTab::HardwareGaming,
            download_dir_draft,
            auth_busy: false,
            login_cancel: None,
            auth_status: None,
            modifiers: ModifiersState::empty(),
            recording_keybind: None,
            window_visible: true,
            last_surface_size: (0, 0),
            last_resized_surface: (0, 0),
            needs_repaint: true,
            next_egui_repaint: None,
            last_render: Instant::now(),
            last_interaction: Instant::now(),
            display_frame_interval: Duration::from_micros(16_667),
            should_exit: false,
        };

        app.load_home();
        if app.yt.is_authenticated() {
            app.load_subscriptions_sidebar();
        }
        app
    }

    fn show_osd(&mut self, msg: impl Into<String>) {
        self.player_osd = Some((msg.into(), Instant::now()));
        self.needs_repaint = true;
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now()));
        self.needs_repaint = true;
    }

    fn load_upload_video_path(&mut self, path: PathBuf) {
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("video.mp4")
            .to_string();
        let stem = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled video")
            .to_string();
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        self.upload_draft.open = true;
        self.upload_draft.step = UploadStep::Details;
        self.upload_draft.file_path = Some(path);
        self.upload_draft.filename = filename;
        self.upload_draft.file_size_bytes = size;
        self.upload_draft.title = stem.chars().take(100).collect();
        self.upload_draft.error_message = None;
        self.upload_draft.uploaded_video_id = None;
        self.upload_draft.upload_progress = 0.0;
        self.upload_draft.upload_status.clear();
        self.needs_repaint = true;
    }

    fn save_settings(&self) {
        let _ = self.settings.save();
    }

    fn recompute_hardware_plan(&mut self, restart_video_if_adapter_changed: bool) {
        let prev_adapter = self.active_plan.adapter_index;
        let prev_cpu = self.active_plan.use_cpu_only;
        self.active_plan = self.hw.select_decode_plan(
            self.settings.decode_mode,
            self.settings.upscale_mode,
            self.settings.hdr_mode,
            self.settings.gaming_auto_optimize,
            self.is_gaming,
        );
        self.video.set_processing_options(
            self.active_plan.effective_upscale,
            self.settings.vsr_strength,
            self.settings.cas_sharpness,
            self.active_plan.effective_hdr,
        );
        if restart_video_if_adapter_changed
            && (prev_adapter != self.active_plan.adapter_index || prev_cpu != self.active_plan.use_cpu_only)
            && self.video.is_active()
            && self.video_bundle.is_some()
        {
            self.start_video_from_current_bundle();
        }
    }

    fn current_display_height(&self) -> u32 {
        self.window
            .as_ref()
            .and_then(|w| w.current_monitor())
            .map(|m| m.size().height)
            .unwrap_or(1080)
    }

    fn compute_target_video_dims_and_auto_h(&self) -> (u32, u32, u32) {
        if self.pip.is_open() {
            let (pw, ph, disp_h) = self.last_pip_size;
            let auto_h = if self.settings.pip.auto_res_by_pip_size {
                VideoStreamBundle::compute_auto_target_height(
                    ph,
                    disp_h,
                    true,
                    self.active_plan.effective_upscale.is_enabled(),
                    self.is_gaming,
                )
            } else {
                1080
            };
            return (pw.max(320), ph.max(180), auto_h);
        }
        let disp_h = self.current_display_height();
        if self.fullscreen {
            let disp_w = self
                .window
                .as_ref()
                .and_then(|w| w.current_monitor())
                .map(|m| m.size().width)
                .unwrap_or(1920);
            let auto_h = VideoStreamBundle::compute_auto_target_height(
                disp_h,
                disp_h,
                false,
                self.active_plan.effective_upscale.is_enabled(),
                self.is_gaming,
            );
            return (disp_w.min(3840), disp_h.min(2160), auto_h);
        }
        let win_w = self.last_surface_size.0.max(1280);
        let win_h = self.last_surface_size.1.max(720);
        let is_short_mode = self.active_page == NavPage::Shorts
            || self
                .current_video
                .as_ref()
                .map(|v| v.is_short)
                .unwrap_or(false);
        if is_short_mode {
            // Portrait 9:16 target dimensions so vertical 1080p Shorts decode & upscale RAZOR-SHARP!
            let target_h = ((win_h as f32 * 0.92).round() as u32).clamp(720, 1920);
            let target_w = ((target_h * 9) / 16).clamp(404, 1080);
            return (target_w, target_h, 1080);
        }
        let player_w = if self.settings.theater_mode {
            win_w.min(1920)
        } else {
            ((win_w as f32) * 0.65) as u32
        }
        .clamp(640, 2560);
        let player_h = (player_w * 9 / 16).clamp(360, 1440);
        let auto_h = VideoStreamBundle::compute_auto_target_height(
            player_h,
            disp_h,
            false,
            self.active_plan.effective_upscale.is_enabled(),
            self.is_gaming,
        );
        (player_w, player_h, auto_h)
    }

    fn start_video_from_current_bundle(&mut self) {
        let Some(ref bundle) = self.video_bundle else {
            return;
        };
        let (tw, th, auto_h) = self.compute_target_video_dims_and_auto_h();
        self.last_auto_height = auto_h;
        self.video.set_target_dimensions(tw, th);
        let prefer_hdr = self.active_plan.effective_hdr != crate::model::HdrMode::Off;
        let candidates = bundle.ordered_candidates(
            self.settings.video_quality,
            auto_h,
            prefer_hdr,
            self.settings.codec_preference,
            self.active_plan.av1_hw_supported,
        );
        if candidates.is_empty() {
            return;
        }
        let start_ms = (self.audio.position_secs().max(0.0) * 1000.0) as u64;
        self.video.sync_audio_clock(start_ms, self.audio.is_playing());
        self.video.start_online(candidates, self.active_plan.clone(), start_ms);
        self.needs_repaint = true;
    }

    fn open_video(&mut self, video: VideoItem) {
        let vid_id = video.video_id.clone();
        // Record in Watch History (unless user paused watch history!)
        if !self.settings.watch_history_paused {
            self.settings.watch_history.retain(|v| v.video_id != vid_id);
            self.settings.watch_history.insert(0, video.clone());
            self.settings.watch_history.truncate(200);
            self.save_settings();
        }

        self.current_video = Some(video.clone());
        if self.hold_2x_active {
            self.hold_2x_active = false;
            self.audio.set_playback_speed(self.settings.playback_speed);
        }
        self.audio.set_looping(video.is_short);
        if video.is_short {
            if let Some(pos) = self.home_shorts.iter().position(|s| s.video_id == vid_id) {
                self.shorts_index = pos;
            } else {
                self.home_shorts.insert(0, video.clone());
                self.shorts_index = 0;
            }
            self.active_page = NavPage::Shorts;
        } else {
            self.active_page = NavPage::Watch;
        }
        self.watch_desc_expanded = false;
        self.player_menu_open = false;
        self.video_bundle = None;
        self.video_loading = true;
        self.awaiting_video_first_frame = None;
        self.audio.stop();
        self.video.stop();

        // Check offline playback first
        if let Some(ref local_audio) = video.local_audio_path {
            if local_audio.exists() {
                let has_local_vid = video
                    .local_video_path
                    .as_ref()
                    .map(|p| p.exists())
                    .unwrap_or(false);
                // Hold audio until frame #1 if we also have a local video track!
                let gen = self.audio.load_and_play(
                    AudioSourceSpec::LocalFile {
                        path: local_audio.clone(),
                        loudness_db: None,
                    },
                    !has_local_vid,
                );
                self.current_generation = gen;
                if let Some(ref local_vid) = video.local_video_path {
                    if local_vid.exists() {
                        self.awaiting_video_first_frame = Some(Instant::now());
                        let (tw, th, _) = self.compute_target_video_dims_and_auto_h();
                        self.video.set_target_dimensions(tw, th);
                        self.video.start_local(local_vid.clone(), self.active_plan.clone(), 0);
                    }
                }
                if !has_local_vid {
                    self.video_loading = false;
                }
                self.needs_repaint = true;
                return;
            }
        }

        // Resolve online audio + ALL video streams (up to 8K/4K/1080p Premium/HDR/AV1)
        // On warm media_cache hit (< 20 min old), start audio + video SYNCHRONOUSLY on this exact
        // click frame (0 ms channel/frame bounce)!
        self.media_req_counter += 1;
        let req_id = self.media_req_counter;
        let cached_media = self
            .media_cache
            .get(&vid_id)
            .filter(|(_, _, ts)| ts.elapsed() < Duration::from_secs(20 * 60))
            .map(|(a, b, _)| (a.clone(), b.clone()));
        if let Some((audio_stream, vbundle)) = cached_media {
            let has_video_stream = !vbundle.streams.is_empty();
            let gen = self.audio.load_and_play(
                AudioSourceSpec::HttpStream {
                    url: audio_stream.url,
                    user_agent: audio_stream.user_agent,
                    extension: audio_stream.extension,
                    content_length: audio_stream.content_length,
                    duration_ms: audio_stream.duration_ms,
                    loudness_db: audio_stream.loudness_db,
                },
                !has_video_stream,
            );
            self.current_generation = gen;
            if !self.settings.watch_history_paused {
                if let Some(track_url) = vbundle.playback_tracking_url.clone() {
                    let yt_tr = self.yt.clone();
                    let vid_tr = video.video_id.clone();
                    self.rt.spawn(async move {
                        yt_tr.report_watch_history_playback(&track_url, &vid_tr).await;
                    });
                }
            }
            self.video_bundle = Some(vbundle);
            if has_video_stream {
                self.awaiting_video_first_frame = Some(Instant::now());
                self.start_video_from_current_bundle();
            } else {
                self.video_loading = false;
            }
            self.discord.update(PresenceUpdate {
                video: Some(video.clone()),
                is_playing: true,
                position_secs: 0.0,
                duration_secs: audio_stream.duration_ms.unwrap_or(0) as f64 / 1000.0,
                show_buttons: true,
            });
        } else {
            let yt = self.yt.clone();
            let tx = self.async_tx.clone();
            let aq = self.settings.audio_quality;
            let v_clone = video.clone();
            self.rt.spawn(async move {
                let result = yt.resolve_media_streams(&v_clone.video_id, aq).await;
                let _ = tx.send(AsyncMsg::MediaResolved {
                    req_id,
                    video: v_clone,
                    resume_secs: None,
                    result,
                });
            });
        }

        // Also fetch (or use cached) full Watch Page metadata (description, chapters, likes, comments, related videos)
        self.selected_related_chip = None;
        self.comment_sort_newest = false;
        self.comment_draft.clear();
        self.comment_focused = false;
        self.reply_target_idx = None;
        self.reply_draft.clear();
        self.watch_live_chat.clear();
        self.watch_live_chat_draft.clear();
        self.live_chat_polling = false;
        self.watch_drawer_open = false;
        if let Some(cached) = self.watch_cache.get(&vid_id).cloned() {
            self.watch_loading = false;
            self.watch_data = Some(cached);
        } else {
            self.watch_loading = true;
            self.watch_data = None;
            let yt2 = self.yt.clone();
            let tx2 = self.async_tx.clone();
            let v_meta = video.clone();
            self.rt.spawn(async move {
                let res = yt2.get_watch_page(&v_meta.video_id, Some(&v_meta)).await;
                let _ = tx2.send(AsyncMsg::WatchLoaded {
                    video_id: v_meta.video_id,
                    result: res,
                });
            });
        }

        // Prefetch the next Short's Watch metadata AND stream URLs in background so swiping Shorts is instant!
        if video.is_short {
            if let Some(next_short) = self.home_shorts.get(self.shorts_index + 1).cloned() {
                if !self.watch_cache.contains_key(&next_short.video_id) {
                    let yt_pre = self.yt.clone();
                    let tx_pre = self.async_tx.clone();
                    let ns_meta = next_short.clone();
                    self.rt.spawn(async move {
                        let res = yt_pre
                            .get_watch_page(&ns_meta.video_id, Some(&ns_meta))
                            .await;
                        let _ = tx_pre.send(AsyncMsg::WatchLoaded {
                            video_id: ns_meta.video_id,
                            result: res,
                        });
                    });
                }
                let has_fresh_media = self
                    .media_cache
                    .get(&next_short.video_id)
                    .map(|(_, _, ts)| ts.elapsed() < Duration::from_secs(20 * 60))
                    .unwrap_or(false);
                if !has_fresh_media && self.media_prefetching.insert(next_short.video_id.clone()) {
                    let yt_pre = self.yt.clone();
                    let tx_pre = self.async_tx.clone();
                    let aq = self.settings.audio_quality;
                    let ns_id = next_short.video_id.clone();
                    self.rt.spawn(async move {
                        let result = yt_pre.resolve_media_streams(&ns_id, aq).await;
                        let _ = tx_pre.send(AsyncMsg::MediaPrefetched {
                            video_id: ns_id,
                            result,
                        });
                    });
                }
            }
        }

        self.needs_repaint = true;
    }

    fn load_home(&mut self) {
        self.home_loading = true;
        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let res = yt.get_home_feed().await;
            let _ = tx.send(AsyncMsg::HomeLoaded(res));
        });
    }

    fn load_shorts_feed(&mut self) {
        if self.shorts_loading {
            return;
        }
        self.shorts_loading = true;
        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let res = yt.get_shorts_feed().await;
            let _ = tx.send(AsyncMsg::ShortsLoaded(res));
        });
    }

    fn load_home_chip(&mut self, chip: Option<FeedChip>) {
        self.selected_home_chip = chip.as_ref().map(|c| c.label.clone());
        self.home_videos.clear();
        self.home_continuation = None;
        match chip {
            Some(c) if c.token.is_some() => {
                let tok = c.token.unwrap();
                self.home_loading = true;
                let yt = self.yt.clone();
                let tx = self.async_tx.clone();
                self.rt.spawn(async move {
                    let res = yt.get_browse_continuation(&tok).await;
                    let _ = tx.send(AsyncMsg::HomeLoaded(res));
                });
            }
            Some(c) if c.label != "All" => {
                let lbl = c.label.clone();
                self.home_loading = true;
                let yt = self.yt.clone();
                let tx = self.async_tx.clone();
                self.rt.spawn(async move {
                    let res = if lbl.eq_ignore_ascii_case("Recently uploaded") {
                        yt.search_with_params("new video 2026", "CAI%3D").await
                    } else {
                        let (q, filter) = if lbl.contains("4K") {
                            ("4k hdr video", SearchFilter::Uhd4k)
                        } else if lbl.contains("Live") {
                            ("live stream", SearchFilter::Live)
                        } else {
                            (lbl.as_str(), SearchFilter::Videos)
                        };
                        yt.search(q, filter).await
                    }
                    .map(|mut sr| {
                        sr.videos.retain(|v| !v.is_short);
                        let cont = sr
                            .continuation
                            .map(|c| format!("search_cont:{c}"))
                            .or_else(|| Some("anon_page:1".to_string()));
                        HomeFeed {
                            chips: Vec::new(),
                            videos: sr.videos,
                            shorts: Vec::new(),
                            continuation: cont,
                        }
                    });
                    let _ = tx.send(AsyncMsg::HomeLoaded(res));
                });
            }
            _ => self.load_home(),
        }
    }

    fn load_more_home(&mut self) {
        if self.home_loading || self.home_loading_more {
            return;
        }
        let tok = self
            .home_continuation
            .take()
            .unwrap_or_else(|| "anon_page:1".to_string());
        self.home_loading_more = true;
        let selected_chip = self.selected_home_chip.clone();
        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let res = yt
                .get_more_home_feed(&tok, selected_chip.as_deref())
                .await;
            let _ = tx.send(AsyncMsg::HomeMoreLoaded {
                prev_token: tok,
                result: res,
            });
        });
    }

    fn load_more_shorts(&mut self) {
        if self.shorts_loading || self.shorts_loading_more {
            return;
        }
        self.shorts_loading_more = true;
        self.shorts_batch += 1;
        let batch = self.shorts_batch;
        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let res = yt.get_more_shorts_feed(batch).await;
            let _ = tx.send(AsyncMsg::ShortsMoreLoaded(res));
        });
    }

    fn load_more_search(&mut self) {
        if self.search_loading || self.search_loading_more {
            return;
        }
        let Some(tok) = self
            .search_results
            .as_mut()
            .and_then(|r| r.continuation.take())
        else {
            return;
        };
        self.search_loading_more = true;
        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let res = yt.get_search_continuation(&tok).await;
            let _ = tx.send(AsyncMsg::SearchMoreLoaded(res));
        });
    }

    fn load_browse_page(&mut self, page: NavPage, browse_id: &'static str) {
        self.active_page = page;
        self.feed_loading = true;
        self.feed_videos.clear();
        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let res = yt.get_browse_feed(browse_id).await;
            let _ = tx.send(AsyncMsg::FeedLoaded { page, result: res });
        });
    }

    fn load_subscriptions_sidebar(&mut self) {
        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            if let Ok(list) = yt.get_subscriptions_list().await {
                let _ = tx.send(AsyncMsg::SubscriptionsListLoaded(list));
            }
        });
    }

    fn run_search(&mut self, query: String, filter: SearchFilter) {
        let q = query.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.search_input = q.clone();
        self.search_filter = filter;
        self.search_dropdown_open = false;
        self.active_page = NavPage::Search;
        self.search_loading = true;
        self.settings.recent_searches.retain(|s| !s.eq_ignore_ascii_case(&q));
        self.settings.recent_searches.insert(0, q.clone());
        self.settings.recent_searches.truncate(12);
        self.save_settings();

        let yt = self.yt.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let res = yt.search(&q, filter).await;
            let _ = tx.send(AsyncMsg::SearchLoaded(res));
        });
    }

    fn set_fullscreen(&mut self, enable: bool) {
        if self.fullscreen == enable {
            return;
        }
        self.fullscreen = enable;
        self.player_menu_open = false;
        if let Some(ref win) = self.window {
            if enable {
                if self.pip.is_open() {
                    self.pip.close();
                }
                self.fullscreen_was_max = win.is_maximized();
                win.set_fullscreen(Some(Fullscreen::Borderless(None)));
            } else {
                win.set_fullscreen(None);
                if self.fullscreen_was_max {
                    win.set_maximized(true);
                }
            }
        }
        let (tw, th, auto_h) = self.compute_target_video_dims_and_auto_h();
        self.video.set_target_dimensions(tw, th);
        if self.settings.video_quality == VideoQuality::Auto && auto_h != self.last_auto_height && self.video_bundle.is_some() {
            self.start_video_from_current_bundle();
        }
        self.needs_repaint = true;
    }

    fn toggle_pip(&mut self) {
        if self.pip.is_open() {
            self.pip.close();
            let (tw, th, auto_h) = self.compute_target_video_dims_and_auto_h();
            self.video.set_target_dimensions(tw, th);
            if self.settings.video_quality == VideoQuality::Auto && auto_h != self.last_auto_height && self.video_bundle.is_some() {
                self.start_video_from_current_bundle();
            }
        } else if self.current_video.is_some() {
            if self.fullscreen {
                self.set_fullscreen(false);
            }
            let hud = self.build_pip_hud();
            self.pip.open(self.settings.pip.clone(), hud);
            if let Some(f) = self.video.latest_shared_frame() {
                self.pip.push_frame(f);
            }
        } else {
            self.show_toast("Play a video first to pop out Picture-in-Picture");
        }
        self.needs_repaint = true;
    }

    fn build_pip_hud(&self) -> PipHudState {
        let stats = self.video.active_stats();
        let badge = stats
            .as_ref()
            .map(|s| s.badge.clone())
            .unwrap_or_else(|| "Auto".into());
        let vsr_hardware_active = stats
            .as_ref()
            .map(|s| s.vsr_hardware_active)
            .unwrap_or(false);
        PipHudState {
            title: self
                .current_video
                .as_ref()
                .map(|v| v.title.clone())
                .unwrap_or_default(),
            badge,
            is_playing: self.audio.is_playing(),
            pos_secs: self.audio.position_secs(),
            dur_secs: self.audio.duration_secs(),
            buffered_frac: self.video.buffered_fraction(),
            volume: self.settings.volume,
            muted: self.settings.muted,
            speed: self.settings.playback_speed,
            upscale_enabled: self.active_plan.effective_upscale.is_enabled(),
            vsr_hardware_active,
            gaming_mode: self.is_gaming,
        }
    }

    fn play_next_related(&mut self) {
        if !self.active_playlist_queue.is_empty()
            && self.active_playlist_index + 1 < self.active_playlist_queue.len()
        {
            self.active_playlist_index += 1;
            let next = self.active_playlist_queue[self.active_playlist_index].clone();
            self.open_video(next);
            return;
        }
        if let Some(next) = self
            .watch_data
            .as_ref()
            .and_then(|w| w.related_videos.first())
            .cloned()
        {
            self.open_video(next);
        }
    }

    fn handle_keybind_action(&mut self, action: KeybindAction) {
        match action {
            KeybindAction::PlayPause => {
                self.audio.toggle_play_pause();
                self.needs_repaint = true;
            }
            KeybindAction::NextVideo => self.play_next_related(),
            KeybindAction::PrevVideo => {
                if self.settings.watch_history.len() > 1 {
                    let prev = self.settings.watch_history[1].clone();
                    self.open_video(prev);
                }
            }
            KeybindAction::VolumeUp => {
                let v = (self.settings.volume + 0.05).clamp(0.0, 1.0);
                self.settings.volume = v;
                self.settings.muted = false;
                self.audio.set_volume(v);
                self.audio.set_muted(false);
                self.save_settings();
            }
            KeybindAction::VolumeDown => {
                let v = (self.settings.volume - 0.05).clamp(0.0, 1.0);
                self.settings.volume = v;
                self.audio.set_volume(v);
                self.save_settings();
            }
            KeybindAction::MuteToggle => {
                self.settings.muted = !self.settings.muted;
                self.audio.set_muted(self.settings.muted);
                self.save_settings();
            }
            KeybindAction::SeekForward => {
                let t = (self.audio.position_secs() + 10.0).min(self.audio.duration_secs().max(0.0));
                self.audio.seek_secs(t);
                self.video.seek_ms((t * 1000.0) as u64);
            }
            KeybindAction::SeekBackward => {
                let t = (self.audio.position_secs() - 10.0).max(0.0);
                self.audio.seek_secs(t);
                self.video.seek_ms((t * 1000.0) as u64);
            }
            KeybindAction::TogglePip => self.toggle_pip(),
            KeybindAction::TogglePipGhost => {
                self.settings.pip.click_through_ghost = !self.settings.pip.click_through_ghost;
                self.pip.set_ghost(self.settings.pip.click_through_ghost);
                self.save_settings();
                self.show_toast(if self.settings.pip.click_through_ghost {
                    "PiP Ghost Click-Through ON (clicks pass through to game)"
                } else {
                    "PiP Ghost Click-Through OFF"
                });
            }
            KeybindAction::ShowHideWindow => {
                if let Some(ref win) = self.window {
                    self.window_visible = !self.window_visible;
                    win.set_visible(self.window_visible);
                    if self.window_visible {
                        win.focus_window();
                    }
                }
            }
        }
        self.needs_repaint = true;
    }

    fn poll_background_events(&mut self) {
        // 1. Live gaming detection every 4 seconds (avoids restarting video on brief alt-tabs!)
        if self.last_game_check.elapsed() >= Duration::from_secs(4) {
            self.last_game_check = Instant::now();
            // Prefetch Up Next video streams when <= 15s remain so Autoplay Next transitions in 0ms!
            if self.active_page == NavPage::Watch
                && self.settings.autoplay_next
                && self.audio.is_playing()
            {
                let dur = self.audio.duration_secs();
                let pos = self.audio.position_secs();
                if dur > 15.0 && (dur - pos) <= 15.0 {
                    if let Some(next_id) = self
                        .watch_data
                        .as_ref()
                        .and_then(|w| w.related_videos.first())
                        .map(|v| v.video_id.clone())
                    {
                        let fresh = self
                            .media_cache
                            .get(&next_id)
                            .map(|(_, _, ts)| ts.elapsed() < Duration::from_secs(20 * 60))
                            .unwrap_or(false);
                        if !fresh && self.media_prefetching.insert(next_id.clone()) {
                            let yt_pre = self.yt.clone();
                            let tx_pre = self.async_tx.clone();
                            let aq = self.settings.audio_quality;
                            self.rt.spawn(async move {
                                let result = yt_pre.resolve_media_streams(&next_id, aq).await;
                                let _ = tx_pre.send(AsyncMsg::MediaPrefetched {
                                    video_id: next_id,
                                    result,
                                });
                            });
                        }
                    }
                }
            }
            let gaming_now = detect_active_game();
            if gaming_now != self.is_gaming {
                self.is_gaming = gaming_now;
                self.recompute_hardware_plan(true);
                if gaming_now && self.settings.gaming_auto_optimize {
                    self.show_toast(format!("Gaming detected: {}", self.active_plan.reason));
                }
                self.needs_repaint = true;
            }
        }

        // 1b. Poll Live Chat every 3 seconds when watching an active YouTube Live stream!
        if self.active_page == NavPage::Watch
            && !self.live_chat_polling
            && self.last_live_chat_poll.elapsed() >= Duration::from_secs(3)
        {
            if let Some(ref wd) = self.watch_data {
                if let Some(ref cont) = wd.live_chat_continuation {
                    self.live_chat_polling = true;
                    self.last_live_chat_poll = Instant::now();
                    let yt_lc = self.yt.clone();
                    let tx_lc = self.async_tx.clone();
                    let vid_id = wd.video.video_id.clone();
                    let tok = cont.clone();
                    self.rt.spawn(async move {
                        let result = yt_lc.get_live_chat(&tok).await;
                        let _ = tx_lc.send(AsyncMsg::LiveChatPolled {
                            video_id: vid_id,
                            result,
                        });
                    });
                }
            }
        }

        // 2. Poll async image decoder (thumbnails & channel avatars) + sync video clock & PiP!
        if self.images.poll(&self.egui_ctx) {
            self.needs_repaint = true;
        }
        let pos_ms = (self.audio.position_secs().max(0.0) * 1000.0) as u64;
        let is_playing = self.audio.is_playing() || self.awaiting_video_first_frame.is_some();
        self.video.sync_audio_clock(pos_ms, is_playing);
        if self.video.poll_texture(&self.egui_ctx) {
            // Release synchronized A/V startup gate on exact millisecond frame #1 arrives!
            if self.awaiting_video_first_frame.take().is_some() {
                self.video_loading = false;
                self.audio.play();
                let sync_ms = (self.audio.position_secs().max(0.0) * 1000.0) as u64;
                self.video.sync_audio_clock(sync_ms, true);
            }
            if self.pip.is_open() {
                if let Some(frame) = self.video.latest_shared_frame() {
                    self.pip.push_frame(frame);
                }
            }
            self.needs_repaint = true;
        }
        // Hard A/V sync gate: NEVER release audio on a timer while video is still actively
        // decoding frame #1! Only release early if all video backends genuinely failed (!is_active).
        if self.awaiting_video_first_frame.is_some() && !self.video.is_active() {
            self.awaiting_video_first_frame = None;
            self.video_loading = false;
            self.audio.play();
            self.show_toast("Video decoder unavailable — playing audio");
            self.needs_repaint = true;
        }
        if self.pip.is_open() && self.last_pip_hud_sync.elapsed() >= Duration::from_millis(250) {
            self.last_pip_hud_sync = Instant::now();
            self.pip.update_hud(self.build_pip_hud());
        }

        // 3. Process PiP window user events (resize -> auto resolution, ghost, seek, volume, etc.)
        while let Some(ev) = self.pip.try_recv_event() {
            match ev {
                PipEvent::TogglePlayPause => self.audio.toggle_play_pause(),
                PipEvent::ToggleMute => {
                    self.settings.muted = !self.settings.muted;
                    self.audio.set_muted(self.settings.muted);
                    self.save_settings();
                }
                PipEvent::CycleSpeed => {
                    let cur = self.settings.playback_speed;
                    let next = if cur < 1.15 {
                        1.25
                    } else if cur < 1.4 {
                        1.5
                    } else if cur < 1.9 {
                        2.0
                    } else {
                        1.0
                    };
                    self.settings.playback_speed = next;
                    self.audio.set_playback_speed(next);
                    self.save_settings();
                }
                PipEvent::SeekDelta(d) => {
                    let t = (self.audio.position_secs() + d).clamp(0.0, self.audio.duration_secs().max(0.0));
                    self.audio.seek_secs(t);
                    self.video.seek_ms((t * 1000.0) as u64);
                }
                PipEvent::SeekTo(t) => {
                    self.audio.seek_secs(t);
                    self.video.seek_ms((t * 1000.0) as u64);
                }
                PipEvent::NextVideo => self.play_next_related(),
                PipEvent::VolumeDelta(dv) => {
                    let v = (self.settings.volume + dv).clamp(0.0, 1.0);
                    self.settings.volume = v;
                    self.settings.muted = false;
                    self.audio.set_volume(v);
                    self.audio.set_muted(false);
                    self.save_settings();
                }
                PipEvent::ToggleUpscale => {
                    let next = if self.settings.upscale_mode.is_enabled() {
                        crate::model::UpscaleMode::Off
                    } else {
                        crate::model::UpscaleMode::Auto
                    };
                    self.settings.upscale_mode = next;
                    self.save_settings();
                    self.recompute_hardware_plan(false);
                }
                PipEvent::ToggleGhost(g) => {
                    self.settings.pip.click_through_ghost = g;
                    self.save_settings();
                }
                PipEvent::OpacityChanged(o) => {
                    self.settings.pip.opacity = o;
                    self.save_settings();
                }
                PipEvent::Resized {
                    width,
                    height,
                    pos_x,
                    pos_y,
                    display_h,
                } => {
                    self.settings.pip.width = width;
                    self.settings.pip.height = height;
                    self.settings.pip.pos_x = Some(pos_x);
                    self.settings.pip.pos_y = Some(pos_y);
                    self.last_pip_size = (width.max(240) as u32, height.max(135) as u32, display_h);
                    self.save_settings();

                    // PiP-SIZE-AWARE AUTO RESOLUTION:
                    // Dynamically adjust stream resolution to match PiP window size relative to display!
                    let (tw, th, auto_h) = self.compute_target_video_dims_and_auto_h();
                    self.video.set_target_dimensions(tw, th);
                    if self.settings.video_quality == VideoQuality::Auto
                        && self.settings.pip.auto_res_by_pip_size
                        && auto_h != self.last_auto_height
                        && self.video_bundle.is_some()
                    {
                        self.start_video_from_current_bundle();
                    }
                }
                PipEvent::RestoreMain => {
                    self.pip.close();
                    if let Some(ref win) = self.window {
                        win.set_visible(true);
                        self.window_visible = true;
                        win.set_minimized(false);
                        win.focus_window();
                    }
                    let (tw, th, auto_h) = self.compute_target_video_dims_and_auto_h();
                    self.video.set_target_dimensions(tw, th);
                    if self.settings.video_quality == VideoQuality::Auto
                        && auto_h != self.last_auto_height
                        && self.video_bundle.is_some()
                    {
                        self.start_video_from_current_bundle();
                    }
                }
                PipEvent::Closed => {
                    self.audio.pause();
                    self.video.stop();
                }
            }
            self.needs_repaint = true;
        }

        // 4. Global hotkeys & tray events
        while let Some(act) = self.hotkeys.try_recv_action() {
            self.handle_keybind_action(act);
        }
        while let Some(tev) = self.tray.try_recv() {
            match tev {
                TrayEvent::ShowHide => self.handle_keybind_action(KeybindAction::ShowHideWindow),
                TrayEvent::PlayPause => self.handle_keybind_action(KeybindAction::PlayPause),
                TrayEvent::NextTrack => self.handle_keybind_action(KeybindAction::NextVideo),
                TrayEvent::PrevTrack => self.handle_keybind_action(KeybindAction::PrevVideo),
                TrayEvent::Quit => self.should_exit = true,
            }
        }

        // 5. Audio events
        while let Some(ev) = self.audio.try_recv_event() {
            match ev {
                AudioEvent::TrackEnded { generation } if generation == self.current_generation => {
                    // On YouTube Shorts, seamlessly loop the Short instead of stopping or jumping to Watch!
                    let is_short = self.active_page == NavPage::Shorts
                        || self
                            .current_video
                            .as_ref()
                            .map(|v| v.is_short)
                            .unwrap_or(false);
                    if is_short {
                        self.audio.seek_secs(0.0);
                        self.audio.play();
                    } else if self.settings.autoplay_next {
                        self.play_next_related();
                    }
                }
                AudioEvent::StreamStalled { generation, position_secs }
                    if generation == self.current_generation =>
                {
                    if let Some(vid) = self.current_video.clone() {
                        self.media_req_counter += 1;
                        let req_id = self.media_req_counter;
                        let yt = self.yt.clone();
                        let tx = self.async_tx.clone();
                        let aq = self.settings.audio_quality;
                        self.rt.spawn(async move {
                            let res = yt.resolve_media_streams(&vid.video_id, aq).await;
                            let _ = tx.send(AsyncMsg::MediaResolved {
                                req_id,
                                video: vid,
                                resume_secs: Some(position_secs),
                                result: res,
                            });
                        });
                    }
                }
                _ => {}
            }
        }

        // 6. Offline download events
        while let Some(oev) = self.offline.try_recv_event() {
            if let OfflineEvent::Progress {
                status: crate::model::DownloadStatus::Completed,
                ..
            } = oev
            {
                self.show_toast("Video downloaded for offline viewing");
            }
            self.needs_repaint = true;
        }

        // 7. Debounced live search suggestions
        if let Some((q, at)) = self.pending_suggest.clone() {
            if at.elapsed() >= Duration::from_millis(160) {
                self.pending_suggest = None;
                let yt = self.yt.clone();
                let tx = self.async_tx.clone();
                self.rt.spawn(async move {
                    if let Ok(s) = yt.get_search_suggestions(&q).await {
                        let _ = tx.send(AsyncMsg::SearchSuggestLoaded(s));
                    }
                });
            }
        }

        // 8. Async Innertube messages
        while let Ok(msg) = self.async_rx.try_recv() {
            match msg {
                AsyncMsg::HomeLoaded(res) => {
                    self.home_loading = false;
                    self.home_loading_more = false;
                    match res {
                        Ok(feed) => {
                            if !feed.chips.is_empty() {
                                self.home_chips = feed.chips;
                            }
                            self.home_videos = feed.videos;
                            if !feed.shorts.is_empty() {
                                self.home_shorts = feed.shorts;
                            }
                            self.home_continuation = feed
                                .continuation
                                .or_else(|| Some("anon_page:1".to_string()));
                        }
                        Err(e) => self.show_toast(format!("Home load failed: {e}")),
                    }
                }
                AsyncMsg::HomeMoreLoaded { prev_token, result } => {
                    self.home_loading_more = false;
                    match result {
                        Ok(feed) => {
                            for v in feed.videos {
                                if !self.home_videos.iter().any(|e| e.video_id == v.video_id) {
                                    self.home_videos.push(v);
                                }
                            }
                            self.home_continuation = feed
                                .continuation
                                .or_else(|| Some("anon_page:2".to_string()));
                        }
                        Err(_) => {
                            // Restore cursor so the next scroll smoothly retries instead of dying!
                            self.home_continuation = Some(prev_token);
                        }
                    }
                }
                AsyncMsg::FeedLoaded { page, result } => {
                    self.feed_loading = false;
                    if page == self.active_page {
                        if let Ok(feed) = result {
                            self.feed_videos = feed.videos;
                        }
                    }
                }
                AsyncMsg::HistoryLoaded { result } => {
                    self.feed_loading = false;
                    if self.active_page == NavPage::History {
                        if let Ok((feed, tokens)) = result {
                            self.feed_videos = feed.videos;
                            self.history_remove_tokens = tokens;
                        }
                    }
                }
                AsyncMsg::SubscriptionsListLoaded(list) => {
                    self.subscriptions_list = list;
                }
                AsyncMsg::SearchLoaded(res) => {
                    self.search_loading = false;
                    self.search_loading_more = false;
                    match res {
                        Ok(sr) => self.search_results = Some(sr),
                        Err(e) => self.show_toast(format!("Search failed: {e}")),
                    }
                }
                AsyncMsg::SearchMoreLoaded(res) => {
                    self.search_loading_more = false;
                    if let (Ok(more), Some(ref mut cur)) = (res, self.search_results.as_mut()) {
                        for v in more.videos {
                            if !cur.videos.iter().any(|e| e.video_id == v.video_id) {
                                cur.videos.push(v);
                            }
                        }
                        cur.continuation = more.continuation;
                    }
                }
                AsyncMsg::SearchSuggestLoaded(s) => {
                    if s.query == self.search_input.trim() {
                        self.search_suggestions = s;
                    }
                }
                AsyncMsg::WatchLoaded { video_id, result } => {
                    if let Ok(wd) = result {
                        if self.watch_cache.len() >= 32 {
                            self.watch_cache.clear();
                        }
                        self.watch_cache.insert(video_id.clone(), wd.clone());
                        if self.current_video.as_ref().map(|v| v.video_id.as_str()) == Some(&video_id) {
                            self.watch_loading = false;
                            self.watch_data = Some(wd);
                        }
                    } else if self.current_video.as_ref().map(|v| v.video_id.as_str()) == Some(&video_id) {
                        self.watch_loading = false;
                    }
                }
                AsyncMsg::ChannelLoaded(res) => {
                    self.channel_loading = false;
                    match res {
                        Ok(ch) => self.channel_info = Some(ch),
                        Err(e) => self.show_toast(format!("Channel load failed: {e}")),
                    }
                }
                AsyncMsg::ChannelTabLoaded {
                    channel_id,
                    kind,
                    result,
                } => {
                    self.channel_loading = false;
                    if let Ok(tab_ch) = result {
                        if let Some(ref mut cur) = self.channel_info {
                            if cur.channel_id == channel_id {
                                cur.active_tab = kind;
                                if !tab_ch.tabs.is_empty() {
                                    cur.tabs = tab_ch.tabs;
                                }
                                if !tab_ch.sort_chips.is_empty() {
                                    cur.sort_chips = tab_ch.sort_chips;
                                }
                                match kind {
                                    ChannelTabKind::Home => {
                                        if !tab_ch.home_shelves.is_empty() {
                                            cur.home_shelves = tab_ch.home_shelves;
                                        }
                                        if !tab_ch.videos.is_empty() {
                                            cur.videos = tab_ch.videos;
                                        }
                                    }
                                    ChannelTabKind::Videos => cur.videos = tab_ch.videos,
                                    ChannelTabKind::Shorts => cur.shorts = tab_ch.shorts,
                                    ChannelTabKind::Live => {
                                        cur.live_videos = if !tab_ch.live_videos.is_empty() {
                                            tab_ch.live_videos
                                        } else {
                                            tab_ch.videos
                                        };
                                    }
                                    ChannelTabKind::Playlists => cur.playlists = tab_ch.playlists,
                                    ChannelTabKind::Posts => cur.posts = tab_ch.posts,
                                    ChannelTabKind::Search => cur.search_results = tab_ch.search_results,
                                }
                            }
                        } else {
                            self.channel_info = Some(tab_ch);
                        }
                    }
                }
                AsyncMsg::ChannelSearchLoaded { channel_id, result } => {
                    self.channel_loading = false;
                    if let (Ok(vids), Some(ref mut cur)) = (result, self.channel_info.as_mut()) {
                        if cur.channel_id == channel_id {
                            cur.active_tab = ChannelTabKind::Search;
                            cur.search_results = vids;
                        }
                    }
                }
                AsyncMsg::ChannelSortLoaded {
                    channel_id,
                    label,
                    result,
                } => {
                    self.channel_loading = false;
                    if let (Ok(feed), Some(ref mut cur)) = (result, self.channel_info.as_mut()) {
                        if cur.channel_id == channel_id {
                            for chip in &mut cur.sort_chips {
                                chip.is_selected = chip.label == label;
                            }
                            if !feed.videos.is_empty() {
                                if cur.active_tab == ChannelTabKind::Live {
                                    cur.live_videos = feed.videos;
                                } else {
                                    cur.videos = feed.videos;
                                }
                            }
                        }
                    }
                }
                AsyncMsg::PlaylistLoaded(res) => {
                    self.playlist_loading = false;
                    match res {
                        Ok(pl) => self.playlist_data = Some(pl),
                        Err(e) => self.show_toast(format!("Playlist load failed: {e}")),
                    }
                }
                AsyncMsg::ShortsLoaded(res) => {
                    self.shorts_loading = false;
                    match res {
                        Ok(shorts) if !shorts.is_empty() => {
                            self.home_shorts = shorts;
                            self.shorts_index = 0;
                            // Warm Watch metadata for first 2 Shorts so creator/likes/comments appear instantly!
                            for s in self.home_shorts.iter().take(2).cloned() {
                                if !self.watch_cache.contains_key(&s.video_id) {
                                    let yt_p = self.yt.clone();
                                    let tx_p = self.async_tx.clone();
                                    self.rt.spawn(async move {
                                        let res = yt_p.get_watch_page(&s.video_id, Some(&s)).await;
                                        let _ = tx_p.send(AsyncMsg::WatchLoaded {
                                            video_id: s.video_id,
                                            result: res,
                                        });
                                    });
                                }
                            }
                            if self.active_page == NavPage::Shorts {
                                let mut first = self.home_shorts[0].clone();
                                first.is_short = true;
                                self.open_video(first);
                                self.active_page = NavPage::Shorts;
                            }
                        }
                        Ok(_) => self.show_toast("No Shorts returned right now"),
                        Err(e) => self.show_toast(format!("Shorts load failed: {e}")),
                    }
                }
                AsyncMsg::ShortsMoreLoaded(res) => {
                    self.shorts_loading_more = false;
                    if let Ok(more) = res {
                        for s in more {
                            if !self.home_shorts.iter().any(|e| e.video_id == s.video_id) {
                                self.home_shorts.push(s);
                            }
                        }
                    }
                }
                AsyncMsg::MediaResolved {
                    req_id,
                    video,
                    resume_secs,
                    result,
                } => {
                    if req_id != self.media_req_counter {
                        continue;
                    }
                    // Never start a newly resolved video/Short if the user already navigated to another menu!
                    if (video.is_short && self.active_page != NavPage::Shorts)
                        || (!video.is_short && self.active_page != NavPage::Watch)
                    {
                        self.video_loading = false;
                        self.awaiting_video_first_frame = None;
                        continue;
                    }
                    match result {
                        Ok((audio_stream, vbundle)) => {
                            if self.media_cache.len() >= 24 {
                                if let Some(oldest_key) = self
                                    .media_cache
                                    .iter()
                                    .min_by_key(|(_, (_, _, ts))| *ts)
                                    .map(|(k, _)| k.clone())
                                {
                                    self.media_cache.remove(&oldest_key);
                                }
                            }
                            self.media_cache.insert(
                                video.video_id.clone(),
                                (audio_stream.clone(), vbundle.clone(), Instant::now()),
                            );
                            let has_video_stream = !vbundle.streams.is_empty();
                            // Synchronized A/V startup: load audio paused while GPU decoder decodes frame #1!
                            let gen = self.audio.load_and_play(
                                AudioSourceSpec::HttpStream {
                                    url: audio_stream.url,
                                    user_agent: audio_stream.user_agent,
                                    extension: audio_stream.extension,
                                    content_length: audio_stream.content_length,
                                    duration_ms: audio_stream.duration_ms,
                                    loudness_db: audio_stream.loudness_db,
                                },
                                !has_video_stream,
                            );
                            self.current_generation = gen;
                            if let Some(sec) = resume_secs {
                                self.audio.seek_secs(sec);
                            }
                            self.video_bundle = Some(vbundle.clone());
                            // Sync playback to user's real YouTube account Watch History unless paused!
                            if !self.settings.watch_history_paused {
                                if let Some(track_url) = vbundle.playback_tracking_url.clone() {
                                    let yt_tr = self.yt.clone();
                                    let vid_tr = video.video_id.clone();
                                    self.rt.spawn(async move {
                                        yt_tr.report_watch_history_playback(&track_url, &vid_tr).await;
                                    });
                                }
                            }
                            if has_video_stream {
                                self.awaiting_video_first_frame = Some(Instant::now());
                                self.start_video_from_current_bundle();
                            } else {
                                self.video_loading = false;
                            }
                            self.discord.update(PresenceUpdate {
                                video: Some(video),
                                is_playing: true,
                                position_secs: resume_secs.unwrap_or(0.0),
                                duration_secs: audio_stream.duration_ms.unwrap_or(0) as f64 / 1000.0,
                                show_buttons: true,
                            });
                        }
                        Err(e) => {
                            self.video_loading = false;
                            self.awaiting_video_first_frame = None;
                            self.show_toast(format!("Playback failed: {e}"));
                        }
                    }
                }
                AsyncMsg::MediaPrefetched { video_id, result } => {
                    self.media_prefetching.remove(&video_id);
                    if let Ok((audio_stream, vbundle)) = result {
                        // Also prewarm chunk 0 (128 KB) of BOTH audio and top-ranked video stream in RAM
                        // so clicking a hovered video, swiping Shorts, or Autoplay Next has 0 ms network wait!
                        crate::audio::stream_source::prewarm_stream_chunk0(
                            self.yt.http_client().clone(),
                            self.rt.handle(),
                            audio_stream.url.clone(),
                            audio_stream.user_agent.clone(),
                            audio_stream.content_length,
                            crate::audio::stream_source::AUDIO_CHUNK_SIZE,
                        );
                        let (_, _, auto_h) = self.compute_target_video_dims_and_auto_h();
                        let prefer_hdr = self.active_plan.effective_hdr != crate::model::HdrMode::Off;
                        let cands = vbundle.ordered_candidates(
                            self.settings.video_quality,
                            auto_h,
                            prefer_hdr,
                            self.settings.codec_preference,
                            self.active_plan.av1_hw_supported,
                        );
                        if let Some(top_vid) = cands.first() {
                            crate::audio::stream_source::prewarm_stream_chunk0(
                                self.yt.http_client().clone(),
                                self.rt.handle(),
                                top_vid.url.clone(),
                                top_vid.user_agent.clone(),
                                top_vid.content_length,
                                crate::audio::stream_source::VIDEO_CHUNK_SIZE,
                            );
                        }

                        if self.media_cache.len() >= 24 {
                            if let Some(oldest_key) = self
                                .media_cache
                                .iter()
                                .min_by_key(|(_, (_, _, ts))| *ts)
                                .map(|(k, _)| k.clone())
                            {
                                self.media_cache.remove(&oldest_key);
                            }
                        }
                        self.media_cache
                            .insert(video_id, (audio_stream, vbundle, Instant::now()));
                    }
                }
                AsyncMsg::DownloadResolved { video, result } => {
                    match result {
                        Ok((audio, bundle)) => {
                            let best_vid = bundle
                                .ordered_candidates(
                                    self.settings.video_quality,
                                    1080,
                                    false,
                                    self.settings.codec_preference,
                                    self.active_plan.av1_hw_supported,
                                )
                                .into_iter()
                                .next();
                            self.offline.enqueue_download(
                                self.rt.handle(),
                                self.yt.http_client().clone(),
                                video,
                                audio,
                                best_vid,
                            );
                            self.show_toast("Started offline download");
                        }
                        Err(e) => self.show_toast(format!("Download failed: {e}")),
                    }
                }
                AsyncMsg::AuthVerified {
                    cookie_header,
                    auth_user,
                    result,
                } => {
                    self.auth_busy = false;
                    match result {
                        Ok(acct) => {
                            let _ = save_credentials(&StoredCredentials {
                                cookie_header,
                                auth_user_index: auth_user,
                            });
                            self.settings.account_info = Some(acct);
                            self.settings.auth_user_index = auth_user;
                            self.save_settings();
                            self.auth_status = Some((true, "Signed in to YouTube!".into()));
                            self.home_videos.clear();
                            self.selected_home_chip = None;
                            self.home_continuation = None;
                            self.load_home();
                            self.load_subscriptions_sidebar();
                        }
                        Err(e) => {
                            self.auth_status = Some((false, e));
                        }
                    }
                }
                AsyncMsg::CommentPosted { video_id, text, result } => {
                    match result {
                        Ok(()) => {
                            let author = self
                                .settings
                                .account_info
                                .as_ref()
                                .map(|a| a.handle.clone().unwrap_or_else(|| a.name.clone()))
                                .unwrap_or_else(|| "You".to_string());
                            let avatar = self
                                .settings
                                .account_info
                                .as_ref()
                                .and_then(|a| a.avatar_url.clone());
                            let new_c = VideoComment {
                                comment_id: format!("local-{}", Instant::now().elapsed().as_nanos()),
                                author,
                                author_avatar_url: avatar,
                                published_text: "Just now".to_string(),
                                text,
                                like_count: String::new(),
                                reply_count: None,
                                is_pinned: false,
                                is_hearted: false,
                                is_liked: false,
                                is_disliked: false,
                                like_action: None,
                                dislike_action: None,
                                reply_params: None,
                                replies_continuation: None,
                                replies: Vec::new(),
                                replies_expanded: false,
                                replies_loading: false,
                            };
                            if let Some(ref mut wd) = self.watch_data {
                                if wd.video.video_id == video_id {
                                    wd.comments.insert(0, new_c);
                                }
                            }
                            self.show_toast("Comment added");
                        }
                        Err(e) => self.show_toast(format!("Comment failed: {e}")),
                    }
                }
                AsyncMsg::CommentReplyPosted { video_id, comment_idx, text, result } => {
                    match result {
                        Ok(()) => {
                            let author = self
                                .settings
                                .account_info
                                .as_ref()
                                .map(|a| a.handle.clone().unwrap_or_else(|| a.name.clone()))
                                .unwrap_or_else(|| "You".to_string());
                            let avatar = self
                                .settings
                                .account_info
                                .as_ref()
                                .and_then(|a| a.avatar_url.clone());
                            let new_r = VideoComment {
                                comment_id: String::new(),
                                author,
                                author_avatar_url: avatar,
                                published_text: "Just now".to_string(),
                                text,
                                like_count: String::new(),
                                reply_count: None,
                                is_pinned: false,
                                is_hearted: false,
                                is_liked: false,
                                is_disliked: false,
                                like_action: None,
                                dislike_action: None,
                                reply_params: None,
                                replies_continuation: None,
                                replies: Vec::new(),
                                replies_expanded: false,
                                replies_loading: false,
                            };
                            if let Some(ref mut wd) = self.watch_data {
                                if wd.video.video_id == video_id {
                                    if let Some(c) = wd.comments.get_mut(comment_idx) {
                                        c.replies.push(new_r);
                                        c.replies_expanded = true;
                                    }
                                }
                            }
                            self.show_toast("Reply added");
                        }
                        Err(e) => self.show_toast(format!("Reply failed: {e}")),
                    }
                }
                AsyncMsg::CommentRepliesLoaded { video_id, comment_idx, result } => {
                    if let Some(ref mut wd) = self.watch_data {
                        if wd.video.video_id == video_id {
                            if let Some(c) = wd.comments.get_mut(comment_idx) {
                                c.replies_loading = false;
                                if let Ok(reps) = result {
                                    c.replies = reps;
                                    c.replies_expanded = true;
                                }
                            }
                        }
                    }
                }
                AsyncMsg::LiveChatPolled { video_id, result } => {
                    self.live_chat_polling = false;
                    if let Ok((next_cont, send_params, msgs)) = result {
                        if let Some(ref mut wd) = self.watch_data {
                            if wd.video.video_id == video_id {
                                if next_cont.is_some() {
                                    wd.live_chat_continuation = next_cont;
                                }
                                if send_params.is_some() {
                                    wd.live_chat_send_params = send_params;
                                }
                                for m in msgs {
                                    if m.id.is_empty() || !self.watch_live_chat.iter().any(|e| e.id == m.id) {
                                        self.watch_live_chat.push(m);
                                    }
                                }
                                if self.watch_live_chat.len() > 150 {
                                    let drain = self.watch_live_chat.len() - 150;
                                    self.watch_live_chat.drain(..drain);
                                }
                            }
                        }
                    }
                }
                AsyncMsg::LiveChatSent { is_studio, text, result } => {
                    match result {
                        Ok(()) => {
                            let author = self
                                .settings
                                .account_info
                                .as_ref()
                                .map(|a| a.name.clone())
                                .unwrap_or_else(|| "You".to_string());
                            let avatar = self
                                .settings
                                .account_info
                                .as_ref()
                                .and_then(|a| a.avatar_url.clone());
                            let msg = LiveChatMessage {
                                id: format!("local-{}", Instant::now().elapsed().as_nanos()),
                                author,
                                author_avatar_url: avatar,
                                text,
                                timestamp_text: "Just now".to_string(),
                                is_owner: is_studio,
                                is_moderator: false,
                                is_member: false,
                                superchat_amount: None,
                            };
                            if is_studio {
                                self.live_studio.chat_messages.push(msg);
                            } else {
                                self.watch_live_chat.push(msg);
                            }
                        }
                        Err(e) => self.show_toast(format!("Chat failed: {e}")),
                    }
                }
                AsyncMsg::UploadProgress { progress, status } => {
                    self.upload_draft.upload_progress = progress;
                    self.upload_draft.upload_status = status;
                }
                AsyncMsg::UploadFinished(res) => {
                    self.upload_draft.uploading = false;
                    match res {
                        Ok(vid_id) => {
                            self.upload_draft.upload_progress = 1.0;
                            self.upload_draft.upload_status = "Upload complete!".to_string();
                            self.upload_draft.uploaded_video_id = Some(vid_id);
                            self.upload_draft.error_message = None;
                            self.show_toast("Video uploaded to YouTube!");
                        }
                        Err(e) => {
                            self.upload_draft.error_message = Some(e.clone());
                            self.show_toast(format!("Upload: {e}"));
                        }
                    }
                }
                AsyncMsg::LiveStudioFetched(res) => {
                    match res {
                        Ok((key, rtmp, backup)) => {
                            if !key.is_empty() {
                                self.live_studio.stream_key = key;
                            }
                            self.live_studio.rtmp_url = rtmp;
                            self.live_studio.backup_rtmp_url = backup;
                            self.show_toast("Synced YouTube Live Control Room");
                        }
                        Err(e) => {
                            self.live_studio.status_banner = Some(e);
                        }
                    }
                }
            }
            self.needs_repaint = true;
        }
    }

    fn apply_intents(&mut self, intents: Vec<UiIntent>) {
        for intent in intents {
            match intent {
                UiIntent::OpenVideo(v) => {
                    self.active_playlist_queue.clear();
                    self.open_video(v);
                }
                UiIntent::OpenChannel(cid) => {
                    self.active_page = NavPage::Channel;
                    self.channel_loading = true;
                    self.channel_info = None;
                    self.channel_search_open = false;
                    self.channel_search_query.clear();
                    self.channel_about_open = false;
                    let yt = self.yt.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let res = yt.get_channel(&cid).await;
                        let _ = tx.send(AsyncMsg::ChannelLoaded(res));
                    });
                }
                UiIntent::SelectChannelTab {
                    channel_id,
                    kind,
                    params,
                } => {
                    if let Some(ref mut cur) = self.channel_info {
                        if cur.channel_id == channel_id {
                            cur.active_tab = kind;
                        }
                    }
                    self.channel_loading = true;
                    let yt = self.yt.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let res = yt.get_channel_tab(&channel_id, kind, params).await;
                        let _ = tx.send(AsyncMsg::ChannelTabLoaded {
                            channel_id,
                            kind,
                            result: res,
                        });
                    });
                }
                UiIntent::SearchInChannel { channel_id, query } => {
                    self.channel_loading = true;
                    if let Some(ref mut cur) = self.channel_info {
                        if cur.channel_id == channel_id {
                            cur.active_tab = ChannelTabKind::Search;
                        }
                    }
                    let yt = self.yt.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let res = yt
                            .search_in_channel(&channel_id, &query)
                            .await
                            .map(|c| c.search_results);
                        let _ = tx.send(AsyncMsg::ChannelSearchLoaded {
                            channel_id,
                            result: res,
                        });
                    });
                }
                UiIntent::SelectChannelSortChip {
                    channel_id,
                    label,
                    token,
                } => {
                    if let Some(tok) = token {
                        self.channel_loading = true;
                        let yt = self.yt.clone();
                        let tx = self.async_tx.clone();
                        self.rt.spawn(async move {
                            let res = yt.get_browse_continuation(&tok).await;
                            let _ = tx.send(AsyncMsg::ChannelSortLoaded {
                                channel_id,
                                label,
                                result: res,
                            });
                        });
                    }
                }
                UiIntent::OpenPlaylist(playlist_id) => {
                    self.active_page = NavPage::Playlist;
                    self.playlist_loading = true;
                    self.playlist_data = None;
                    let yt = self.yt.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let res = yt.get_playlist(&playlist_id).await;
                        let _ = tx.send(AsyncMsg::PlaylistLoaded(res));
                    });
                }
                UiIntent::PlayPlaylist {
                    videos,
                    start_index,
                } => {
                    if !videos.is_empty() {
                        let idx = start_index.min(videos.len() - 1);
                        let target = videos[idx].clone();
                        self.active_playlist_queue = videos;
                        self.active_playlist_index = idx;
                        self.open_video(target);
                    }
                }
                UiIntent::JumpPlaylistQueue(idx) => {
                    if let Some(target) = self.active_playlist_queue.get(idx).cloned() {
                        self.active_playlist_index = idx;
                        self.open_video(target);
                    }
                }
                UiIntent::ClearPlaylistQueue => {
                    self.active_playlist_queue.clear();
                    self.active_playlist_index = 0;
                }
                UiIntent::LoadShortsFeed => {
                    self.load_shorts_feed();
                }
                UiIntent::GoToPage(page) => {
                    let prev_page = self.active_page;
                    self.audio.set_looping(page == NavPage::Shorts);
                    if prev_page != page {
                        self.nav_history.push(prev_page);
                        if self.nav_history.len() > 24 {
                            self.nav_history.remove(0);
                        }
                    }
                    // Navigating away from Shorts (or away from an unstarted loading video) cancels
                    // any in-flight media resolution & stops playback cleanly so audio NEVER leaks on other menus!
                    if prev_page == NavPage::Shorts && page != NavPage::Shorts {
                        self.media_req_counter += 1;
                        self.awaiting_video_first_frame = None;
                        self.video_loading = false;
                        self.audio.stop();
                        self.video.stop();
                        self.shorts_comments_open = false;
                        self.player_menu_open = false;
                    } else if prev_page != page
                        && page != NavPage::Watch
                        && page != NavPage::Shorts
                        && (self.awaiting_video_first_frame.is_some() || self.video_loading)
                    {
                        self.media_req_counter += 1;
                        self.awaiting_video_first_frame = None;
                        self.video_loading = false;
                        self.audio.stop();
                        self.video.stop();
                    }
                    self.active_page = page;
                    self.watch_drawer_open = false;
                    self.account_menu_open = false;
                    match page {
                        NavPage::Home if self.home_videos.is_empty() => self.load_home(),
                        NavPage::Subscriptions => self.load_browse_page(page, "FEsubscriptions"),
                        NavPage::History if self.yt.is_authenticated() => {
                            self.feed_loading = true;
                            self.feed_videos.clear();
                            let yt = self.yt.clone();
                            let tx = self.async_tx.clone();
                            self.rt.spawn(async move {
                                let result = yt.get_history_with_tokens().await;
                                let _ = tx.send(AsyncMsg::HistoryLoaded { result });
                            });
                        }
                        NavPage::WatchLater if self.yt.is_authenticated() => {
                            self.load_browse_page(page, "VLWL");
                        }
                        NavPage::Trending => self.load_browse_page(page, "FEtrending"),
                        NavPage::Gaming => self.load_browse_page(page, "UCQvWX73GQygcwXOTSf_VDVg"),
                        NavPage::Music => self.load_browse_page(page, "UC-9-kyTW8ZkZNDHQJ6FgpwQ"),
                        NavPage::Liked => self.load_browse_page(page, "VLLL"),
                        NavPage::Shorts => {
                            if self.home_shorts.is_empty() {
                                self.load_shorts_feed();
                            } else if let Some(first) = self.home_shorts.get(self.shorts_index).cloned() {
                                let already_loaded = self
                                    .current_video
                                    .as_ref()
                                    .map(|c| c.video_id == first.video_id)
                                    .unwrap_or(false);
                                if already_loaded {
                                    self.audio.play();
                                } else {
                                    let mut sh = first;
                                    sh.is_short = true;
                                    self.open_video(sh);
                                }
                                self.active_page = NavPage::Shorts;
                            }
                        }
                        _ => {}
                    }
                }
                UiIntent::SelectHomeChip(chip) => self.load_home_chip(chip),
                UiIntent::SelectRelatedChip(label) => {
                    self.selected_related_chip = if label.eq_ignore_ascii_case("All") {
                        None
                    } else {
                        Some(label)
                    };
                }
                UiIntent::LoadMoreHome => self.load_more_home(),
                UiIntent::LoadMoreSearch => self.load_more_search(),
                UiIntent::RunSearch { query, filter } => self.run_search(query, filter),
                UiIntent::TogglePlayPause => {
                    // Never break the synchronized A/V startup gate by starting audio before video frame #1!
                    if self.awaiting_video_first_frame.is_none() {
                        self.audio.toggle_play_pause();
                    }
                }
                UiIntent::ToggleAutoplay => {
                    self.settings.autoplay_next = !self.settings.autoplay_next;
                    self.save_settings();
                    self.show_toast(if self.settings.autoplay_next {
                        "Autoplay is on"
                    } else {
                        "Autoplay is off"
                    });
                }
                UiIntent::ToggleCommentSort => {
                    self.comment_sort_newest = !self.comment_sort_newest;
                }
                UiIntent::StopPlayback => {
                    self.audio.stop();
                    self.video.stop();
                    self.pip.close();
                    self.current_video = None;
                    self.video_bundle = None;
                    self.video_loading = false;
                    self.awaiting_video_first_frame = None;
                }
                UiIntent::PlayNext => self.play_next_related(),
                UiIntent::PlayPrev => self.handle_keybind_action(KeybindAction::PrevVideo),
                UiIntent::SeekTo(sec) => {
                    self.audio.seek_secs(sec);
                    self.video.seek_ms((sec * 1000.0) as u64);
                }
                UiIntent::SetVolume(vol) => {
                    self.settings.volume = vol;
                    self.settings.muted = vol <= 0.001;
                    self.audio.set_volume(vol);
                    self.audio.set_muted(self.settings.muted);
                    self.save_settings();
                }
                UiIntent::ToggleMute => self.handle_keybind_action(KeybindAction::MuteToggle),
                UiIntent::ToggleTheater => {
                    self.settings.theater_mode = !self.settings.theater_mode;
                    self.save_settings();
                }
                UiIntent::ToggleFullscreen => {
                    let next = !self.fullscreen;
                    self.set_fullscreen(next);
                }
                UiIntent::TogglePip => self.toggle_pip(),
                UiIntent::TogglePipGhost => self.handle_keybind_action(KeybindAction::TogglePipGhost),
                UiIntent::SetPipPreset(w, h) => {
                    self.settings.pip.width = w;
                    self.settings.pip.height = h;
                    self.save_settings();
                    self.pip.set_preset_size(w, h);
                }
                UiIntent::SetVideoQuality(q) => {
                    self.settings.video_quality = q;
                    self.save_settings();
                    if self.video_bundle.is_some() {
                        self.start_video_from_current_bundle();
                        self.show_toast(format!("Quality: {}", q.label()));
                    }
                }
                UiIntent::SetUpscaleMode(m) => {
                    self.settings.upscale_mode = m;
                    self.save_settings();
                    self.recompute_hardware_plan(true);
                    self.show_toast(format!("Video Upscaling: {}", m.label()));
                }
                UiIntent::SetHdrMode(h) => {
                    self.settings.hdr_mode = h;
                    self.save_settings();
                    self.recompute_hardware_plan(true);
                    if self.video_bundle.is_some() {
                        self.start_video_from_current_bundle();
                    }
                    self.show_toast(format!("HDR: {}", h.label()));
                }
                UiIntent::SetDecodeMode(d) => {
                    self.settings.decode_mode = d;
                    self.save_settings();
                    self.recompute_hardware_plan(true);
                    self.show_toast(format!("Decode Mode: {}", d.label()));
                }
                UiIntent::SetCodecPref(c) => {
                    self.settings.codec_preference = c;
                    self.save_settings();
                    if self.video_bundle.is_some() {
                        self.start_video_from_current_bundle();
                    }
                    self.show_toast(format!("Codec: {}", c.label()));
                }
                UiIntent::SetPlaybackSpeed(s) => {
                    self.settings.playback_speed = s;
                    self.hold_2x_active = false;
                    self.audio.set_playback_speed(s);
                    self.save_settings();
                    self.show_toast(format!("Playback speed: {s:.2}x"));
                }
                UiIntent::SetHold2xSpeed(enable) => {
                    if enable && !self.hold_2x_active {
                        self.hold_2x_active = true;
                        self.audio.set_playback_speed(2.0);
                    } else if !enable && self.hold_2x_active {
                        self.hold_2x_active = false;
                        self.audio.set_playback_speed(self.settings.playback_speed);
                    }
                }
                UiIntent::ToggleStatsForNerds => {
                    self.settings.show_stats_for_nerds = !self.settings.show_stats_for_nerds;
                    self.save_settings();
                }
                UiIntent::ToggleLike(vid) => {
                    let next = !vid.is_liked.unwrap_or(false);
                    if let Some(ref mut cur) = self.current_video {
                        if cur.video_id == vid.video_id {
                            cur.is_liked = Some(next);
                            if next { cur.is_disliked = Some(false); }
                        }
                    }
                    let yt = self.yt.clone();
                    let ep = if next { "like/like" } else { "like/removelike" };
                    let id = vid.video_id;
                    self.rt.spawn(async move {
                        let _ = yt.set_like_status(&id, ep).await;
                    });
                }
                UiIntent::ToggleDislike(vid) => {
                    let next = !vid.is_disliked.unwrap_or(false);
                    if let Some(ref mut cur) = self.current_video {
                        if cur.video_id == vid.video_id {
                            cur.is_disliked = Some(next);
                            if next { cur.is_liked = Some(false); }
                        }
                    }
                    let yt = self.yt.clone();
                    let ep = if next { "like/dislike" } else { "like/removelike" };
                    let id = vid.video_id;
                    self.rt.spawn(async move {
                        let _ = yt.set_like_status(&id, ep).await;
                    });
                }
                UiIntent::ToggleSubscribe { channel_id, subscribe } => {
                    if let Some(ref mut wd) = self.watch_data {
                        wd.is_subscribed = subscribe;
                    }
                    if let Some(ref mut ch) = self.channel_info {
                        if ch.channel_id == channel_id {
                            ch.is_subscribed = subscribe;
                        }
                    }
                    let yt = self.yt.clone();
                    self.rt.spawn(async move {
                        let _ = yt.set_subscribe(&channel_id, subscribe).await;
                    });
                }
                UiIntent::ToggleWatchLater(vid) => {
                    if self.settings.watch_later.iter().any(|x| x.video_id == vid.video_id) {
                        self.settings.watch_later.retain(|x| x.video_id != vid.video_id);
                        self.show_toast("Removed from Watch Later");
                    } else {
                        self.settings.watch_later.insert(0, vid);
                        self.show_toast("Saved to Watch Later");
                    }
                    self.save_settings();
                }
                UiIntent::RemoveFromHistory(vid_id) => {
                    self.settings.watch_history.retain(|x| x.video_id != vid_id);
                    self.feed_videos.retain(|x| x.video_id != vid_id);
                    if let Some(tok) = self.history_remove_tokens.remove(&vid_id) {
                        let yt = self.yt.clone();
                        self.rt.spawn(async move {
                            let _ = yt.send_feedback_token(&tok).await;
                        });
                    }
                    self.save_settings();
                    self.show_toast("Removed from watch history");
                }
                UiIntent::ClearWatchHistory => {
                    self.settings.watch_history.clear();
                    if self.active_page == NavPage::History {
                        self.feed_videos.clear();
                    }
                    self.save_settings();
                    self.show_toast("Watch history cleared");
                }
                UiIntent::ToggleWatchHistoryPaused => {
                    self.settings.watch_history_paused = !self.settings.watch_history_paused;
                    self.save_settings();
                    self.show_toast(if self.settings.watch_history_paused {
                        "Watch history paused"
                    } else {
                        "Watch history resumed"
                    });
                }
                UiIntent::DownloadVideo(vid) => {
                    let yt = self.yt.clone();
                    let tx = self.async_tx.clone();
                    let aq = self.settings.audio_quality;
                    self.rt.spawn(async move {
                        let res = yt.resolve_media_streams(&vid.video_id, aq).await;
                        let _ = tx.send(AsyncMsg::DownloadResolved { video: vid, result: res });
                    });
                }
                UiIntent::DeleteDownload(vid_id) => {
                    let _ = self.offline.delete_download(&vid_id);
                    self.show_toast("Deleted offline download");
                }
                UiIntent::CopyText { text, toast } => {
                    self.egui_ctx.copy_text(text);
                    self.show_toast(toast);
                }
                UiIntent::OpenShareModal(vid) => {
                    self.share_modal = Some((vid, false));
                }
                UiIntent::StartGoogleSignIn => {
                    if self.auth_busy { continue; }
                    let cancel = Arc::new(AtomicBool::new(false));
                    self.login_cancel = Some(Arc::clone(&cancel));
                    self.auth_busy = true;
                    let yt = self.yt.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        match run_interactive_google_login(yt.http_client().clone(), cancel).await {
                            Ok(login) => {
                                match AuthSession::parse(&login.cookie_header, login.auth_user_index) {
                                    Ok(sess) => {
                                        yt.set_auth(Some(sess));
                                        let res = yt.verify_account().await;
                                        let _ = tx.send(AsyncMsg::AuthVerified {
                                            cookie_header: login.cookie_header,
                                            auth_user: login.auth_user_index,
                                            result: res,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = tx.send(AsyncMsg::AuthVerified {
                                            cookie_header: String::new(),
                                            auth_user: 0,
                                            result: Err(e),
                                        });
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncMsg::AuthVerified {
                                    cookie_header: String::new(),
                                    auth_user: 0,
                                    result: Err(e),
                                });
                            }
                        }
                    });
                }
                UiIntent::CancelGoogleSignIn => {
                    if let Some(ref c) = self.login_cancel {
                        c.store(true, Ordering::SeqCst);
                    }
                    self.auth_busy = false;
                }
                UiIntent::SignOut => {
                    clear_credentials();
                    self.yt.set_auth(None);
                    self.settings.account_info = None;
                    self.subscriptions_list.clear();
                    self.save_settings();
                    self.show_toast("Signed out");
                }
                UiIntent::StartRecordingKeybind(act) => self.recording_keybind = Some(act),
                UiIntent::CancelRecordingKeybind => self.recording_keybind = None,
                UiIntent::ClearKeybind(act) => {
                    if let Some(e) = self.settings.keybinds.get_mut(&act) {
                        e.combo = None;
                        e.enabled = false;
                    }
                    self.hotkeys.apply(self.settings.global_keybinds_enabled, &self.settings.keybinds);
                    self.save_settings();
                }
                UiIntent::ResetDefaultKeybinds => {
                    self.settings.keybinds = default_keybinds();
                    self.hotkeys.apply(self.settings.global_keybinds_enabled, &self.settings.keybinds);
                    self.save_settings();
                }
                UiIntent::ApplyDownloadDir(dir) => {
                    let p = PathBuf::from(dir.trim());
                    self.settings.download_dir = p.clone();
                    self.offline.set_download_dir(p);
                    self.save_settings();
                }
                UiIntent::SettingsChanged => {
                    self.recompute_hardware_plan(false);
                    self.save_settings();
                }
                UiIntent::HotkeysChanged => {
                    self.hotkeys.apply(self.settings.global_keybinds_enabled, &self.settings.keybinds);
                    self.save_settings();
                }
                UiIntent::PipSettingsChanged => {
                    self.pip.update_settings(self.settings.pip.clone());
                    self.save_settings();
                }
                UiIntent::HardwarePlanChanged => {
                    self.save_settings();
                    self.recompute_hardware_plan(true);
                }
                UiIntent::ShortsStep(delta) => {
                    if self.last_shorts_step.elapsed() < Duration::from_millis(320) {
                        continue;
                    }
                    let len = self.home_shorts.len();
                    if len == 0 {
                        continue;
                    }
                    let target = self.shorts_index as isize + delta as isize;
                    if target < 0 || target as usize >= len {
                        if target as usize >= len {
                            self.load_more_shorts();
                        }
                        continue;
                    }
                    let next = target as usize;
                    self.last_shorts_step = Instant::now();
                    self.shorts_prev_thumb_url = self
                        .home_shorts
                        .get(self.shorts_index)
                        .and_then(|s| s.thumbnail_url.clone());
                    self.shorts_slide_dir = if delta >= 0 { 1 } else { -1 };
                    self.shorts_slide_started = Some(Instant::now());
                    self.shorts_index = next;
                    if next + 6 >= len {
                        self.load_more_shorts();
                    }
                    let mut item = self.home_shorts[next].clone();
                    item.is_short = true;
                    self.open_video(item);
                    self.active_page = NavPage::Shorts;
                }
                UiIntent::PrefetchVideo(video_id) => {
                    let already_fresh = self
                        .media_cache
                        .get(&video_id)
                        .map(|(_, _, ts)| ts.elapsed() < Duration::from_secs(20 * 60))
                        .unwrap_or(false);
                    if !already_fresh && !self.media_prefetching.contains(&video_id) {
                        match &self.hover_prefetch {
                            Some((cur_id, since)) if cur_id == &video_id => {
                                if since.elapsed() >= Duration::from_millis(80)
                                    && self.media_prefetching.len() < 2
                                    && self.media_prefetching.insert(video_id.clone())
                                {
                                    let yt_pre = self.yt.clone();
                                    let tx_pre = self.async_tx.clone();
                                    let aq = self.settings.audio_quality;
                                    self.rt.spawn(async move {
                                        let result = yt_pre.resolve_media_streams(&video_id, aq).await;
                                        let _ = tx_pre.send(AsyncMsg::MediaPrefetched {
                                            video_id,
                                            result,
                                        });
                                    });
                                }
                            }
                            _ => {
                                self.hover_prefetch = Some((video_id, Instant::now()));
                            }
                        }
                    }
                }
                UiIntent::PostComment(text) => {
                    if !self.yt.is_authenticated() {
                        self.show_toast("Sign in to post comments");
                    } else if let Some(ref wd) = self.watch_data {
                        if let Some(ref params) = wd.create_comment_params {
                            let yt = self.yt.clone();
                            let tx = self.async_tx.clone();
                            let vid_id = wd.video.video_id.clone();
                            let p = params.clone();
                            let t = text.clone();
                            self.rt.spawn(async move {
                                let result = yt.post_comment(&p, &t).await;
                                let _ = tx.send(AsyncMsg::CommentPosted {
                                    video_id: vid_id,
                                    text: t,
                                    result,
                                });
                            });
                        } else {
                            self.show_toast("Comments are disabled or token unavailable for this video");
                        }
                    }
                }
                UiIntent::PostCommentReply { comment_idx, text } => {
                    if !self.yt.is_authenticated() {
                        self.show_toast("Sign in to reply to comments");
                    } else if let Some(ref wd) = self.watch_data {
                        if let Some(c) = wd.comments.get(comment_idx) {
                            if let Some(ref rp) = c.reply_params {
                                let yt = self.yt.clone();
                                let tx = self.async_tx.clone();
                                let vid_id = wd.video.video_id.clone();
                                let params = rp.clone();
                                let t = text.clone();
                                self.rt.spawn(async move {
                                    let result = yt.post_comment_reply(&params, &t).await;
                                    let _ = tx.send(AsyncMsg::CommentReplyPosted {
                                        video_id: vid_id,
                                        comment_idx,
                                        text: t,
                                        result,
                                    });
                                });
                            } else {
                                self.show_toast("Reply token unavailable for this comment");
                            }
                        }
                    }
                }
                UiIntent::ToggleCommentLike { comment_idx, is_like } => {
                    if !self.yt.is_authenticated() {
                        self.show_toast("Sign in to like or dislike comments");
                    } else if let Some(ref mut wd) = self.watch_data {
                        if let Some(c) = wd.comments.get_mut(comment_idx) {
                            let action = if is_like {
                                c.is_liked = !c.is_liked;
                                if c.is_liked { c.is_disliked = false; }
                                c.like_action.clone()
                            } else {
                                c.is_disliked = !c.is_disliked;
                                if c.is_disliked { c.is_liked = false; }
                                c.dislike_action.clone()
                            };
                            if let Some(act) = action {
                                let yt = self.yt.clone();
                                self.rt.spawn(async move {
                                    let _ = yt.perform_comment_action(&act).await;
                                });
                            }
                        }
                    }
                }
                UiIntent::ToggleCommentReplies(comment_idx) => {
                    if let Some(ref mut wd) = self.watch_data {
                        let vid_id = wd.video.video_id.clone();
                        if let Some(c) = wd.comments.get_mut(comment_idx) {
                            if c.replies_expanded {
                                c.replies_expanded = false;
                            } else if !c.replies.is_empty() {
                                c.replies_expanded = true;
                            } else if let Some(tok) = c.replies_continuation.clone() {
                                c.replies_loading = true;
                                let yt = self.yt.clone();
                                let tx = self.async_tx.clone();
                                self.rt.spawn(async move {
                                    let result = yt.get_comments(&tok).await.map(|(_, _, reps)| reps);
                                    let _ = tx.send(AsyncMsg::CommentRepliesLoaded {
                                        video_id: vid_id,
                                        comment_idx,
                                        result,
                                    });
                                });
                            }
                        }
                    }
                }
                UiIntent::SendWatchLiveChat(text) => {
                    if !self.yt.is_authenticated() {
                        self.show_toast("Sign in to send live chat messages");
                    } else if let Some(ref wd) = self.watch_data {
                        if let Some(ref params) = wd.live_chat_send_params {
                            let yt = self.yt.clone();
                            let tx = self.async_tx.clone();
                            let p = params.clone();
                            let t = text.clone();
                            self.rt.spawn(async move {
                                let result = yt.send_live_chat_message(&p, &t).await;
                                let _ = tx.send(AsyncMsg::LiveChatSent {
                                    is_studio: false,
                                    text: t,
                                    result,
                                });
                            });
                        } else {
                            self.show_toast("Live chat is not accepting messages right now");
                        }
                    }
                }
                UiIntent::SendStudioLiveChat(text) => {
                    let _ = self.async_tx.send(AsyncMsg::LiveChatSent {
                        is_studio: true,
                        text,
                        result: Ok(()),
                    });
                }
                UiIntent::OpenUploadModal => {
                    self.create_menu_open = false;
                    self.upload_draft = UploadDraft {
                        open: true,
                        step: UploadStep::SelectFile,
                        ..Default::default()
                    };
                }
                UiIntent::PickUploadVideoFile => {
                    if let Some(path) = studio::pick_video_file_native() {
                        self.load_upload_video_path(path);
                    }
                }
                UiIntent::PickUploadThumbnailFile => {
                    if let Some(path) = studio::pick_image_file_native() {
                        self.upload_draft.thumbnail_path = Some(path);
                    }
                }
                UiIntent::StartVideoUpload => {
                    if !self.yt.is_authenticated() {
                        self.upload_draft.error_message = Some("Sign in to upload videos to YouTube".to_string());
                    } else if let Some(path) = self.upload_draft.file_path.clone() {
                        self.upload_draft.uploading = true;
                        self.upload_draft.upload_progress = 0.02;
                        self.upload_draft.upload_status = "Starting upload...".to_string();
                        self.upload_draft.error_message = None;
                        let yt = self.yt.clone();
                        let tx = self.async_tx.clone();
                        let tx_p = self.async_tx.clone();
                        let title = self.upload_draft.title.clone();
                        let desc = self.upload_draft.description.clone();
                        let vis = self.upload_draft.visibility;
                        let mfk = self.upload_draft.made_for_kids.unwrap_or(false);
                        let tags = self.upload_draft.tags.clone();
                        self.rt.spawn(async move {
                            let res = yt
                                .upload_video_resumable(
                                    &path,
                                    &title,
                                    &desc,
                                    vis,
                                    mfk,
                                    &tags,
                                    move |progress, status| {
                                        let _ = tx_p.send(AsyncMsg::UploadProgress { progress, status });
                                    },
                                )
                                .await;
                            let _ = tx.send(AsyncMsg::UploadFinished(res));
                        });
                    }
                }
                UiIntent::RefreshLiveStudio => {
                    let yt = self.yt.clone();
                    let tx = self.async_tx.clone();
                    self.rt.spawn(async move {
                        let res = yt.fetch_live_studio_info().await;
                        let _ = tx.send(AsyncMsg::LiveStudioFetched(res));
                    });
                }
                UiIntent::OpenExternalUrl(url) => {
                    let _ = crate::config::open_in_shell(&url);
                }
            }
        }
    }

    fn render_frame(&mut self) {
        let Some(win) = self.window.clone() else { return };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 { return; }
        self.last_surface_size = (size.width, size.height);
        let Some(mut raw_input) = self.egui_winit.as_mut().map(|ew| ew.take_egui_input(&win)) else {
            return;
        };
        let ppp = win.scale_factor() as f32;
        raw_input.screen_rect = Some(Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(size.width as f32 / ppp, size.height as f32 / ppp),
        ));

        let is_playing = self.audio.is_playing();
        let pos_secs = self.audio.position_secs();
        let audio_dur = self.audio.duration_secs();
        let dur_secs = if audio_dur > 0.1 {
            audio_dur
        } else {
            self.current_video
                .as_ref()
                .and_then(|v| v.duration_secs)
                .unwrap_or(0) as f64
        };
        let stats_snap = self.video.active_stats();
        let shorts_slide_progress = match self.shorts_slide_started {
            Some(at) => {
                let p = (at.elapsed().as_secs_f32() / 0.26).clamp(0.0, 1.0);
                if p >= 1.0 {
                    self.shorts_slide_started = None;
                    1.0
                } else {
                    p
                }
            }
            None => 1.0,
        };
        let player_osd_snap = self.player_osd.as_ref().and_then(|(txt, at)| {
            let el = at.elapsed().as_secs_f32();
            if el >= 0.72 {
                None
            } else {
                let alpha = if el < 0.42 { 1.0 } else { ((0.72 - el) / 0.30).clamp(0.0, 1.0) };
                Some((txt.clone(), alpha))
            }
        });
        if player_osd_snap.is_none() {
            self.player_osd = None;
        }
        let mut intents = Vec::new();
        let mut search_bar_rect: Option<Rect> = None;

        self.images.begin_frame();
        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            // 0. True OS Borderless Fullscreen Video Mode
            if self.fullscreen && self.current_video.is_some() {
                egui::CentralPanel::default()
                    .frame(Frame::new().fill(Color32::BLACK).inner_margin(Margin::ZERO))
                    .show(ctx, |ui| {
                        let avail = ui.available_size();
                        let mut vctx = ViewCtx {
                            settings: &mut self.settings,
                            hw: &self.hw,
                            active_plan: &self.active_plan,
                            is_gaming: self.is_gaming,
                            offline: &self.offline,
                            images: &mut self.images,
                            hotkey_report: self.hotkeys.report(),
                            recording_keybind: self.recording_keybind,
                            current_video: self.current_video.as_ref(),
                            is_playing,
                            pos_secs,
                            dur_secs,
                            video_loading: self.video_loading,
                            video_buffered_frac: self.video.buffered_fraction(),
                            video_texture: self.video.current_texture(),
                            video_stats: stats_snap.as_ref(),
                            video_bundle: self.video_bundle.as_ref(),
                            pip_open: self.pip.is_open(),
                            pip_ghost: self.pip.is_ghost(),
                            active_playlist_queue: &self.active_playlist_queue,
                            active_playlist_index: self.active_playlist_index,
                            player_osd: player_osd_snap.as_ref(),
                            player_menu_open: &mut self.player_menu_open,
                            player_menu_page: &mut self.player_menu_page,
                            watch_desc_expanded: &mut self.watch_desc_expanded,
                            home_loading: self.home_loading,
                            home_loading_more: self.home_loading_more,
                            home_chips: &self.home_chips,
                            home_videos: &self.home_videos,
                            home_shorts: &self.home_shorts,
                            home_shorts_offset: &mut self.home_shorts_offset,
                            home_has_more: self.home_continuation.is_some(),
                            selected_home_chip: self.selected_home_chip.as_deref(),
                            feed_loading: self.feed_loading,
                            feed_videos: &self.feed_videos,
                            shorts_loading: self.shorts_loading,
                            shorts_index: self.shorts_index,
                            shorts_comments_open: &mut self.shorts_comments_open,
                            shorts_slide_progress,
                            shorts_slide_dir: self.shorts_slide_dir,
                            shorts_prev_thumb_url: self.shorts_prev_thumb_url.as_deref(),
                            shorts_scroll_accum: &mut self.shorts_scroll_accum,
                            search_query: &self.search_input,
                            search_filter: &mut self.search_filter,
                            search_loading: self.search_loading,
                            search_loading_more: self.search_loading_more,
                            search_results: self.search_results.as_ref(),
                            watch_loading: self.watch_loading,
                            watch_data: self.watch_data.as_ref(),
                            selected_related_chip: self.selected_related_chip.as_deref(),
                            comment_sort_newest: self.comment_sort_newest,
                            comment_draft: &mut self.comment_draft,
                            comment_focused: &mut self.comment_focused,
                            reply_target_idx: &mut self.reply_target_idx,
                            reply_draft: &mut self.reply_draft,
                            watch_live_chat: &self.watch_live_chat,
                            watch_live_chat_draft: &mut self.watch_live_chat_draft,
                            channel_loading: self.channel_loading,
                            channel_info: self.channel_info.as_ref(),
                            channel_search_open: &mut self.channel_search_open,
                            channel_search_query: &mut self.channel_search_query,
                            channel_about_open: &mut self.channel_about_open,
                            playlist_loading: self.playlist_loading,
                            playlist_data: self.playlist_data.as_ref(),
                            settings_tab: &mut self.settings_tab,
                            download_dir_draft: &mut self.download_dir_draft,
                            auth_busy: self.auth_busy,
                            auth_status: self.auth_status.as_ref(),
                        };
                        render_video_player_box(ui, avail, true, &mut vctx, &mut intents);
                    });
                apply_hover_pointer_cursor(ctx);
                return;
            }

            // 1. Exact desktop `youtube.com` Top Header Bar (56px, seamless #0F0F0F, zero harsh divider)
            let mut avatar_btn_rect: Option<Rect> = None;
            let mut create_btn_rect: Option<Rect> = None;
            egui::TopBottomPanel::top("yt_top_header")
                .exact_height(56.0)
                .show_separator_line(false)
                .frame(Frame::new().fill(BG_CANVAS).inner_margin(Margin::symmetric(16, 0)))
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if icon_button(ui, Icon::Menu, 18.0, 38.0, TEXT_PRIMARY, Color32::WHITE, "Guide").clicked() {
                            if self.active_page == NavPage::Watch {
                                self.watch_drawer_open = !self.watch_drawer_open;
                            } else {
                                self.sidebar_collapsed = !self.sidebar_collapsed;
                            }
                        }
                        ui.add_space(6.0);
                        if draw_youtube_logo(ui).clicked() {
                            intents.push(UiIntent::GoToPage(NavPage::Home));
                        }

                        // Dead-centered authentic YouTube pill Search Bar (exact 40px height, inline × clear, 0px gap!)
                        let full_w = ctx.screen_rect().width();
                        let cur_x = ui.cursor().min.x;
                        let right_reserve = 220.0_f32;
                        let max_search_w = (full_w - cur_x - right_reserve - 24.0).max(200.0);
                        let search_w = (full_w * 0.44).clamp(240.0, 620.0).min(max_search_w);
                        let ideal_left = (full_w - search_w) * 0.5;
                        let left_pad = (ideal_left - cur_x).clamp(12.0, (full_w - cur_x - search_w - right_reserve).max(12.0));
                        ui.add_space(left_pad);

                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let input_w = (search_w - 64.0).max(140.0);
                            let sb_resp = Frame::new()
                                .fill(BG_SEARCH)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius { nw: 20, ne: 0, sw: 20, se: 0 })
                                .inner_margin(Margin { left: 16, right: 6, top: 0, bottom: 0 })
                                .show(ui, |ui| {
                                    ui.set_min_size(vec2(input_w, 38.0));
                                    ui.set_max_size(vec2(input_w, 38.0));
                                    ui.horizontal_centered(|ui| {
                                        let prev = self.search_input.clone();
                                        let clear_reserve = if self.search_input.is_empty() { 0.0 } else { 30.0 };
                                        let te = ui.add(
                                            egui::TextEdit::singleline(&mut self.search_input)
                                                .hint_text("Search")
                                                .frame(false)
                                                .desired_width((input_w - 24.0 - clear_reserve).max(80.0)),
                                        );
                                        if self.focus_search_next {
                                            te.request_focus();
                                            self.focus_search_next = false;
                                        }
                                        if te.gained_focus() {
                                            self.search_dropdown_open = true;
                                        }
                                        if self.search_input != prev {
                                            self.search_dropdown_open = true;
                                            let q = self.search_input.trim().to_string();
                                            if !q.is_empty() {
                                                self.pending_suggest = Some((q, Instant::now()));
                                            }
                                        }
                                        if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                            intents.push(UiIntent::RunSearch {
                                                query: self.search_input.clone(),
                                                filter: self.search_filter,
                                            });
                                        }
                                        if !self.search_input.is_empty() {
                                            if icon_button(ui, Icon::Close, 14.0, 28.0, TEXT_PRIMARY, Color32::WHITE, "Clear search").clicked() {
                                                self.search_input.clear();
                                                self.focus_search_next = true;
                                            }
                                        }
                                    });
                                });
                            search_bar_rect = Some(sb_resp.response.rect);

                            let (sbtn_r, sbtn_resp) = ui.allocate_exact_size(vec2(64.0, 40.0), Sense::click());
                            ui.painter().rect_filled(
                                sbtn_r,
                                CornerRadius { nw: 0, ne: 20, sw: 0, se: 20 },
                                if sbtn_resp.hovered() { Color32::from_rgb(46, 46, 46) } else { BG_SEARCH_BTN },
                            );
                            ui.painter().rect_stroke(
                                sbtn_r,
                                CornerRadius { nw: 0, ne: 20, sw: 0, se: 20 },
                                Stroke::new(1.0_f32, BORDER_SUBTLE),
                                egui::StrokeKind::Inside,
                            );
                            icons::paint_icon(ui.painter(), sbtn_r.center(), 17.0, Icon::Search, TEXT_PRIMARY);
                            if sbtn_resp.clicked() {
                                intents.push(UiIntent::RunSearch {
                                    query: self.search_input.clone(),
                                    filter: self.search_filter,
                                });
                            }
                        });

                        // Right side: Gaming badge + PiP quick toggle + Settings + Account avatar / Sign in pill
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(ref acct) = self.settings.account_info {
                                let av = self.images.get_or_load_row(None, acct.avatar_url.as_deref());
                                let av_resp = draw_avatar_circle(ui, av.as_ref(), 32.0, &acct.name);
                                avatar_btn_rect = Some(av_resp.rect);
                                if av_resp.clicked() {
                                    self.account_menu_open = !self.account_menu_open;
                                }
                            } else {
                                // Authentic YouTube blue outline Sign in pill with circular Account icon (triggers sign-in directly!)
                                let sign_lbl = if self.auth_busy { "Signing in..." } else { "Sign in" };
                                let sw = if self.auth_busy { 118.0 } else { 98.0 };
                                let (sr, sresp) = ui.allocate_exact_size(vec2(sw, 36.0), Sense::click());
                                let fill = if sresp.hovered() {
                                    Color32::from_rgba_unmultiplied(62, 166, 255, 42)
                                } else {
                                    Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(sr, CornerRadius::same(18), fill);
                                ui.painter().rect_stroke(sr, CornerRadius::same(18), Stroke::new(1.0_f32, Color32::from_rgb(64, 64, 64)), egui::StrokeKind::Inside);
                                icons::paint_icon(ui.painter(), pos2(sr.left() + 20.0, sr.center().y), 17.5, Icon::Account, GREEN_OK);
                                ui.painter().text(pos2(sr.left() + 36.0, sr.center().y), egui::Align2::LEFT_CENTER, sign_lbl, egui::FontId::proportional(13.5), GREEN_OK);
                                if sresp.clicked() {
                                    if self.auth_busy {
                                        intents.push(UiIntent::CancelGoogleSignIn);
                                    } else {
                                        intents.push(UiIntent::StartGoogleSignIn);
                                    }
                                }
                            }

                            if icon_button(ui, Icon::Settings, 17.0, 36.0, TEXT_PRIMARY, Color32::WHITE, "Settings").clicked() {
                                self.active_page = NavPage::Settings;
                                self.watch_drawer_open = false;
                            }

                            // 1:1 Desktop youtube.com "+ Create" pill button (Upload video / Go live)
                            {
                                let (cr, cresp) = ui.allocate_exact_size(vec2(96.0, 36.0), Sense::click());
                                create_btn_rect = Some(cr);
                                let fill = if cresp.hovered() || self.create_menu_open {
                                    Color32::from_rgb(56, 56, 56)
                                } else {
                                    Color32::from_rgb(39, 39, 39)
                                };
                                ui.painter().rect_filled(cr, CornerRadius::same(18), fill);
                                let plus_c = pos2(cr.left() + 20.0, cr.center().y);
                                ui.painter().line_segment(
                                    [pos2(plus_c.x - 6.0, plus_c.y), pos2(plus_c.x + 6.0, plus_c.y)],
                                    Stroke::new(1.8_f32, TEXT_PRIMARY),
                                );
                                ui.painter().line_segment(
                                    [pos2(plus_c.x, plus_c.y - 6.0), pos2(plus_c.x, plus_c.y + 6.0)],
                                    Stroke::new(1.8_f32, TEXT_PRIMARY),
                                );
                                ui.painter().text(
                                    pos2(cr.left() + 34.0, cr.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Create",
                                    egui::FontId::proportional(13.5),
                                    TEXT_PRIMARY,
                                );
                                if cresp.clicked() {
                                    self.create_menu_open = !self.create_menu_open;
                                    self.account_menu_open = false;
                                }
                            }
                            if self.current_video.is_some()
                                && icon_button(
                                    ui,
                                    Icon::Pip,
                                    17.0,
                                    36.0,
                                    if self.pip.is_open() { GREEN_OK } else { TEXT_PRIMARY },
                                    Color32::WHITE,
                                    "Picture-in-Picture (Alt+P)",
                                )
                                .clicked()
                            {
                                intents.push(UiIntent::TogglePip);
                            }
                            if self.is_gaming {
                                Frame::new()
                                    .fill(Color32::from_rgb(24, 52, 32))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("GAMING iGPU").size(11.0).strong().color(GREEN_ACTIVE));
                                    });
                            }
                        });
                    });
                });

            // 2. Collapsible Left Navigation Sidebar (HIDDEN on Watch page 1:1 with desktop youtube.com;
            //    hamburger opens slide-over overlay drawer on Watch!)
            if self.active_page != NavPage::Watch {
                let side_w = if self.sidebar_collapsed { 72.0 } else { 240.0 };
                egui::SidePanel::left("yt_left_sidebar")
                    .exact_width(side_w)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::new().fill(BG_SIDEBAR).inner_margin(Margin::symmetric(if self.sidebar_collapsed { 6 } else { 12 }, 8)))
                    .show(ctx, |ui| {
                        render_sidebar_contents(
                            ui,
                            self.active_page,
                            self.sidebar_collapsed,
                            &mut self.sidebar_you_expanded,
                            &mut self.sidebar_subs_expanded,
                            &self.subscriptions_list,
                            &mut self.images,
                            &mut intents,
                        );
                    });
            }

            // 3. Central Main Content Area (24px horizontal margin matching desktop youtube.com!)
            egui::CentralPanel::default()
                .frame(Frame::new().fill(BG_CANVAS).inner_margin(Margin::symmetric(24, 12)))
                .show(ctx, |ui| {
                    let mut vctx = ViewCtx {
                        settings: &mut self.settings,
                        hw: &self.hw,
                        active_plan: &self.active_plan,
                        is_gaming: self.is_gaming,
                        offline: &self.offline,
                        images: &mut self.images,
                        hotkey_report: self.hotkeys.report(),
                        recording_keybind: self.recording_keybind,
                        current_video: self.current_video.as_ref(),
                        is_playing,
                        pos_secs,
                        dur_secs,
                        video_loading: self.video_loading,
                        video_buffered_frac: self.video.buffered_fraction(),
                        video_texture: self.video.current_texture(),
                        video_stats: stats_snap.as_ref(),
                        video_bundle: self.video_bundle.as_ref(),
                        pip_open: self.pip.is_open(),
                        pip_ghost: self.pip.is_ghost(),
                        active_playlist_queue: &self.active_playlist_queue,
                        active_playlist_index: self.active_playlist_index,
                        player_osd: player_osd_snap.as_ref(),
                        player_menu_open: &mut self.player_menu_open,
                        player_menu_page: &mut self.player_menu_page,
                        watch_desc_expanded: &mut self.watch_desc_expanded,
                        home_loading: self.home_loading,
                        home_loading_more: self.home_loading_more,
                        home_chips: &self.home_chips,
                        home_videos: &self.home_videos,
                        home_shorts: &self.home_shorts,
                        home_shorts_offset: &mut self.home_shorts_offset,
                        home_has_more: self.home_continuation.is_some(),
                        selected_home_chip: self.selected_home_chip.as_deref(),
                        feed_loading: self.feed_loading,
                        feed_videos: &self.feed_videos,
                        shorts_loading: self.shorts_loading,
                        shorts_index: self.shorts_index,
                        shorts_comments_open: &mut self.shorts_comments_open,
                        shorts_slide_progress,
                        shorts_slide_dir: self.shorts_slide_dir,
                        shorts_prev_thumb_url: self.shorts_prev_thumb_url.as_deref(),
                        shorts_scroll_accum: &mut self.shorts_scroll_accum,
                        search_query: &self.search_input,
                        search_filter: &mut self.search_filter,
                        search_loading: self.search_loading,
                        search_loading_more: self.search_loading_more,
                        search_results: self.search_results.as_ref(),
                        watch_loading: self.watch_loading,
                        watch_data: self.watch_data.as_ref(),
                        selected_related_chip: self.selected_related_chip.as_deref(),
                        comment_sort_newest: self.comment_sort_newest,
                        comment_draft: &mut self.comment_draft,
                        comment_focused: &mut self.comment_focused,
                        reply_target_idx: &mut self.reply_target_idx,
                        reply_draft: &mut self.reply_draft,
                        watch_live_chat: &self.watch_live_chat,
                        watch_live_chat_draft: &mut self.watch_live_chat_draft,
                        channel_loading: self.channel_loading,
                        channel_info: self.channel_info.as_ref(),
                        channel_search_open: &mut self.channel_search_open,
                        channel_search_query: &mut self.channel_search_query,
                        channel_about_open: &mut self.channel_about_open,
                        playlist_loading: self.playlist_loading,
                        playlist_data: self.playlist_data.as_ref(),
                        settings_tab: &mut self.settings_tab,
                        download_dir_draft: &mut self.download_dir_draft,
                        auth_busy: self.auth_busy,
                        auth_status: self.auth_status.as_ref(),
                    };

                    match self.active_page {
                        NavPage::Home => render_home(ui, &mut vctx, &mut intents),
                        NavPage::Watch => render_watch(ui, &mut vctx, &mut intents),
                        NavPage::Search => render_search(ui, &mut vctx, &mut intents),
                        NavPage::Shorts => render_shorts(ui, &mut vctx, &mut intents),
                        NavPage::Channel => render_channel(ui, &mut vctx, &mut intents),
                        NavPage::Playlist => render_playlist_page(ui, &mut vctx, &mut intents),
                        NavPage::Downloads => render_downloads(ui, &mut vctx, &mut intents),
                        NavPage::Settings => render_settings(ui, &mut vctx, &mut intents),
                        NavPage::History => {
                            // Merge local recently-watched videos at the top of YouTube's FEhistory
                            // (deduplicated by video_id) so videos just watched in yt-rust appear
                            // immediately alongside full synced YouTube account Watch History!
                            let mut hist: Vec<VideoItem> = vctx.settings.watch_history.clone();
                            if self.yt.is_authenticated() {
                                for item in vctx.feed_videos {
                                    if !hist.iter().any(|h| h.video_id == item.video_id) {
                                        hist.push(item.clone());
                                    }
                                }
                            }
                            render_history_page(
                                ui,
                                &hist,
                                vctx.feed_loading && hist.is_empty(),
                                vctx.settings.watch_history_paused,
                                vctx.images,
                                &mut intents,
                            );
                        }
                        NavPage::WatchLater => {
                            let wl: Vec<VideoItem> = if self.yt.is_authenticated() && !vctx.feed_videos.is_empty() {
                                vctx.feed_videos.to_vec()
                            } else {
                                vctx.settings.watch_later.clone()
                            };
                            let owner = vctx
                                .settings
                                .account_info
                                .as_ref()
                                .map(|a| a.name.as_str())
                                .unwrap_or("You");
                            render_playlist_collection_page(
                                ui,
                                "Watch later",
                                owner,
                                &wl,
                                vctx.feed_loading && wl.is_empty(),
                                "Save videos to Watch later to find them here.",
                                true,
                                vctx.images,
                                &mut intents,
                            );
                        }
                        NavPage::Subscriptions => render_subscriptions_page(ui, vctx.feed_videos, vctx.feed_loading, vctx.images, &mut intents),
                        NavPage::Liked => {
                            let owner = vctx
                                .settings
                                .account_info
                                .as_ref()
                                .map(|a| a.name.as_str())
                                .unwrap_or("You");
                            render_playlist_collection_page(
                                ui,
                                "Liked videos",
                                owner,
                                vctx.feed_videos,
                                vctx.feed_loading,
                                "Sign in to view your liked videos.",
                                false,
                                vctx.images,
                                &mut intents,
                            );
                        }
                        NavPage::Trending => render_explore_page(ui, "Trending", Icon::Trending, vctx.feed_videos, vctx.feed_loading, "Loading trending videos...", vctx.images, &mut intents),
                        NavPage::Gaming => render_explore_page(ui, "Gaming", Icon::Gaming, vctx.feed_videos, vctx.feed_loading, "Loading gaming videos...", vctx.images, &mut intents),
                        NavPage::Music => render_explore_page(ui, "Music", Icon::Music, vctx.feed_videos, vctx.feed_loading, "Loading music videos...", vctx.images, &mut intents),
                        NavPage::LiveStudio => studio::render_live_studio_page(
                            ui,
                            &mut self.live_studio,
                            vctx.settings.account_info.as_ref(),
                            vctx.images,
                            &mut intents,
                        ),
                    }
                });

            // 3a. "+ Create" Dropdown Menu (1:1 youtube.com Upload video / Go live)
            if self.create_menu_open {
                let anchor = create_btn_rect.unwrap_or_else(|| Rect::from_min_size(pos2(ctx.screen_rect().right() - 220.0, 52.0), vec2(96.0, 36.0)));
                let menu_pos = pos2((anchor.right() - 208.0).max(16.0), anchor.bottom() + 6.0);
                let area = egui::Area::new(egui::Id::new("yt_create_dropdown"))
                    .order(egui::Order::Tooltip)
                    .fade_in(false)
                    .fixed_pos(menu_pos)
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(Color32::from_rgb(40, 40, 40))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 60, 60)))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(0, 8))
                            .show(ui, |ui| {
                                ui.set_width(208.0);
                                if views::yt_popup_menu_row(ui, Icon::Downloads, "Upload video") {
                                    self.create_menu_open = false;
                                    intents.push(UiIntent::OpenUploadModal);
                                }
                                if views::yt_popup_menu_row(ui, Icon::Trending, "Go live") {
                                    self.create_menu_open = false;
                                    self.active_page = NavPage::LiveStudio;
                                    intents.push(UiIntent::RefreshLiveStudio);
                                }
                            });
                    });
                if ctx.input(|i| i.pointer.any_pressed()) {
                    if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
                        if !area.response.rect.contains(pt) && !anchor.contains(pt) {
                            self.create_menu_open = false;
                        }
                    }
                }
            }

            // 3a-2. 1:1 YouTube Studio Upload Dialog Modal
            studio::render_upload_modal(
                ctx,
                &mut self.upload_draft,
                self.yt.is_authenticated(),
                &mut intents,
            );

            // 3b. Watch-Page Slide-Over Navigation Drawer (1:1 with youtube.com/watch hamburger drawer!)
            if self.active_page == NavPage::Watch && self.watch_drawer_open {
                let screen = ctx.screen_rect();
                let scrim = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("yt_watch_drawer_scrim"),
                ));
                scrim.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 145));
                let drawer_area = egui::Area::new(egui::Id::new("yt_watch_drawer"))
                    .order(egui::Order::Tooltip)
                    .fade_in(false)
                    .fixed_pos(pos2(0.0, 0.0))
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(BG_SIDEBAR)
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_min_size(vec2(216.0, screen.height() - 16.0));
                                ui.set_max_size(vec2(216.0, screen.height() - 16.0));
                                ui.allocate_ui_with_layout(
                                    vec2(216.0, 40.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        if icon_button(ui, Icon::Menu, 18.0, 38.0, TEXT_PRIMARY, Color32::WHITE, "Close guide").clicked() {
                                            self.watch_drawer_open = false;
                                        }
                                        ui.add_space(6.0);
                                        if draw_youtube_logo(ui).clicked() {
                                            self.watch_drawer_open = false;
                                            intents.push(UiIntent::GoToPage(NavPage::Home));
                                        }
                                    },
                                );
                                ui.add_space(8.0);
                                render_sidebar_contents(
                                    ui,
                                    self.active_page,
                                    false,
                                    &mut self.sidebar_you_expanded,
                                    &mut self.sidebar_subs_expanded,
                                    &self.subscriptions_list,
                                    &mut self.images,
                                    &mut intents,
                                );
                            });
                    });
                if ctx.input(|i| i.pointer.any_pressed()) {
                    if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
                        if !drawer_area.response.rect.contains(pt) {
                            self.watch_drawer_open = false;
                        }
                    }
                }
            }

            // 3c. Signed-in Account Popover Menu (exact youtube.com avatar dropdown!)
            if self.account_menu_open {
                if let (Some(acct), Some(av_r)) = (self.settings.account_info.clone(), avatar_btn_rect) {
                    let mw = 280.0_f32;
                    let mx = (av_r.right() - mw).max(12.0);
                    let my = av_r.bottom() + 8.0;
                    let area = egui::Area::new(egui::Id::new("yt_account_popover"))
                        .order(egui::Order::Tooltip)
                        .fade_in(false)
                        .fixed_pos(pos2(mx, my))
                        .show(ctx, |ui| {
                            Frame::new()
                                .fill(Color32::from_rgb(40, 40, 40))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(64, 64, 64)))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(0, 10))
                                .show(ui, |ui| {
                                    ui.set_width(mw);
                                    Frame::new().inner_margin(Margin::symmetric(14, 4)).show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let av = self.images.get_or_load_row(None, acct.avatar_url.as_deref());
                                            let _ = draw_avatar_circle(ui, av.as_ref(), 40.0, &acct.name);
                                            ui.add_space(6.0);
                                            ui.vertical(|ui| {
                                                ui.label(RichText::new(&acct.name).size(14.5).strong().color(TEXT_PRIMARY));
                                                if let Some(ref h) = acct.handle {
                                                    ui.label(RichText::new(h).size(12.5).color(Color32::from_rgb(170, 170, 170)));
                                                }
                                            });
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.separator();
                                    ui.add_space(4.0);
                                    if yt_popup_menu_row(ui, Icon::Settings, "Settings") {
                                        self.account_menu_open = false;
                                        self.active_page = NavPage::Settings;
                                    }
                                    if yt_popup_menu_row(ui, Icon::SignOut, "Sign out") {
                                        self.account_menu_open = false;
                                        intents.push(UiIntent::SignOut);
                                    }
                                });
                        });
                    if ctx.input(|i| i.pointer.any_pressed()) {
                        if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
                            if !av_r.contains(pt) && !area.response.rect.contains(pt) {
                                self.account_menu_open = false;
                            }
                        }
                    }
                } else {
                    self.account_menu_open = false;
                }
            }

            // 4. Instant Search Autocomplete Dropdown (authentic left-aligned icon rows + Remove for history!)
            let mut remove_recent: Option<String> = None;
            if self.search_dropdown_open {
                if let Some(sb) = search_bar_rect {
                    let is_recent = self.search_input.trim().is_empty();
                    let queries: Vec<String> = if is_recent {
                        self.settings.recent_searches.iter().take(7).cloned().collect()
                    } else {
                        self.search_suggestions.queries.iter().take(8).cloned().collect()
                    };
                    if !queries.is_empty() {
                        let drop_w = sb.width() + 64.0;
                        let area = egui::Area::new(egui::Id::new("yt_search_suggest_drop"))
                            .order(egui::Order::Tooltip)
                            .fade_in(false)
                            .fixed_pos(pos2(sb.left(), sb.bottom() + 6.0))
                            .show(ctx, |ui| {
                                Frame::new()
                                    .fill(BG_SURFACE)
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(0, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(drop_w);
                                        for q in &queries {
                                            let (rr, resp) = ui.allocate_exact_size(vec2(drop_w, 34.0), Sense::click());
                                            if resp.hovered() {
                                                ui.painter().rect_filled(rr, CornerRadius::ZERO, Color32::from_rgb(56, 56, 56));
                                            }
                                            icons::paint_icon(
                                                ui.painter(),
                                                pos2(rr.left() + 20.0, rr.center().y),
                                                15.0,
                                                if is_recent { Icon::History } else { Icon::Search },
                                                TEXT_PRIMARY,
                                            );
                                            ui.painter().text(
                                                pos2(rr.left() + 42.0, rr.center().y),
                                                egui::Align2::LEFT_CENTER,
                                                q,
                                                egui::FontId::proportional(14.0),
                                                TEXT_PRIMARY,
                                            );
                                            let mut removed_row = false;
                                            if is_recent {
                                                let rem_r = Rect::from_min_max(pos2(rr.right() - 68.0, rr.top()), pos2(rr.right() - 8.0, rr.bottom()));
                                                let rem_resp = ui.interact(rem_r, ui.id().with(("rem_sr", q)), Sense::click());
                                                ui.painter().text(
                                                    rem_r.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "Remove",
                                                    egui::FontId::proportional(12.0),
                                                    if rem_resp.hovered() { Color32::WHITE } else { GREEN_OK },
                                                );
                                                if rem_resp.clicked() {
                                                    remove_recent = Some(q.clone());
                                                    removed_row = true;
                                                }
                                            }
                                            if resp.clicked() && !removed_row {
                                                intents.push(UiIntent::RunSearch {
                                                    query: q.clone(),
                                                    filter: self.search_filter,
                                                });
                                            }
                                        }
                                    });
                            });
                        if ctx.input(|i| i.pointer.any_pressed()) {
                            if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
                                if !sb.contains(pt) && !area.response.rect.contains(pt) {
                                    self.search_dropdown_open = false;
                                }
                            }
                        }
                    }
                }
            }
            if let Some(rem) = remove_recent {
                self.settings.recent_searches.retain(|s| s != &rem);
                let _ = self.settings.save();
            }

            // 5. Authentic Dark YouTube Share Modal (dark backdrop scrim + blue Copy pill + Start-at checkbox!)
            if let Some((ref vid, ref mut include_t)) = self.share_modal.clone() {
                let mut inc = *include_t;
                let mut close_share = false;
                let base_url = if inc && pos_secs > 1.0 {
                    format!("https://youtu.be/{}?t={}", vid.video_id, pos_secs as u64)
                } else {
                    format!("https://youtu.be/{}", vid.video_id)
                };
                let screen = ctx.screen_rect();
                let scrim = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("yt_share_scrim"),
                ));
                scrim.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 165));
                let area = egui::Area::new(egui::Id::new("yt_share_modal"))
                    .order(egui::Order::Tooltip)
                    .fade_in(false)
                    .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(Color32::from_rgb(33, 33, 33))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(58, 58, 58)))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::same(20))
                            .show(ui, |ui| {
                                ui.set_width(420.0_f32.min(screen.width() - 48.0));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Share").size(18.0).strong().color(Color32::WHITE));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if icon_button(ui, Icon::Close, 16.0, 32.0, Color32::from_rgb(170, 170, 170), Color32::WHITE, "Close").clicked() {
                                            close_share = true;
                                        }
                                    });
                                });
                                ui.add_space(12.0);
                                Frame::new()
                                    .fill(BG_SEARCH)
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let mut disp = base_url.clone();
                                            ui.add(
                                                egui::TextEdit::singleline(&mut disp)
                                                    .frame(false)
                                                    .desired_width(ui.available_width() - 78.0),
                                            );
                                            let copy_btn = egui::Button::new(
                                                RichText::new("Copy").size(13.5).strong().color(Color32::from_rgb(15, 15, 15)),
                                            )
                                            .fill(GREEN_OK)
                                            .corner_radius(CornerRadius::same(18))
                                            .min_size(vec2(68.0, 32.0));
                                            if ui.add(copy_btn).clicked() {
                                                intents.push(UiIntent::CopyText {
                                                    text: base_url.clone(),
                                                    toast: "Link copied to clipboard".into(),
                                                });
                                                close_share = true;
                                            }
                                        });
                                    });
                                ui.add_space(12.0);
                                ui.checkbox(&mut inc, format!("Start at {}", format_duration(pos_secs as u64)));
                            });
                    });
                if ctx.input(|i| i.pointer.any_pressed()) {
                    if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
                        if !area.response.rect.contains(pt) {
                            close_share = true;
                        }
                    }
                }
                if close_share {
                    self.share_modal = None;
                } else if let Some((_, ref mut flag)) = self.share_modal {
                    *flag = inc;
                }
            }

            // 5b. Floating Bottom-Right Miniplayer when browsing away from Watch (without OS PiP open)
            if self.active_page != NavPage::Watch
                && self.active_page != NavPage::Shorts
                && !self.pip.is_open()
            {
                if let Some(ref cur) = self.current_video {
                    if !cur.is_short {
                        render_miniplayer(
                            ctx,
                            cur,
                            is_playing,
                            pos_secs,
                            dur_secs,
                            self.video.current_texture(),
                            &mut self.images,
                            &mut intents,
                        );
                    }
                }
            }

            // 6. Floating Toast
            if let Some((ref msg, _)) = self.status_toast {
                let screen = ctx.screen_rect();
                egui::Area::new(egui::Id::new("yt_toast"))
                    .order(egui::Order::Tooltip)
                    .fade_in(false)
                    .fixed_pos(pos2(24.0, screen.bottom() - 56.0))
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(Color32::from_rgb(36, 36, 36))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(70, 70, 70)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).size(13.0).color(Color32::WHITE));
                            });
                    });
            }

            apply_hover_pointer_cursor(ctx);
        });

        self.images.end_frame();
        if let Some(ew) = self.egui_winit.as_mut() {
            ew.handle_platform_output(&win, full_output.platform_output);
        }
        self.next_egui_repaint = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|vp| {
                if vp.repaint_delay == Duration::MAX { None } else { Some(Instant::now() + vp.repaint_delay) }
            });

        self.rasterizer.apply_textures_delta(&full_output.textures_delta);
        let clipped = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);

        if let Some(ref mut surface) = self.surface {
            if let (Some(nw), Some(nh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
                if (size.width, size.height) != self.last_resized_surface {
                    let _ = surface.resize(nw, nh);
                    self.last_resized_surface = (size.width, size.height);
                }
                if let Ok(mut buf) = surface.buffer_mut() {
                    self.rasterizer.paint(
                        &mut buf,
                        size.width as usize,
                        size.height as usize,
                        full_output.pixels_per_point,
                        BG_CANVAS,
                        &clipped,
                    );
                    let _ = buf.present();
                }
            }
        }
        self.rasterizer.free_textures(&full_output.textures_delta);

        self.apply_intents(intents);
        self.last_render = Instant::now();
        self.needs_repaint = false;
    }
}

impl ApplicationHandler for YtApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = WindowAttributes::default()
            .with_title("YouTube")
            .with_inner_size(LogicalSize::new(
                self.settings.window_width as f64,
                self.settings.window_height as f64,
            ))
            .with_maximized(self.settings.window_maximized);
        if let Some(icon) = create_youtube_window_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }
        let win = Arc::new(event_loop.create_window(attrs).expect("Failed creating window"));
        #[cfg(windows)]
        apply_win32_dark_chrome(&win);
        self.video.set_wake_window(Arc::clone(&win));

        if let Some(mhz) = win.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            let hz = (mhz as f64 / 1000.0).clamp(30.0, 240.0);
            self.display_frame_interval = Duration::from_secs_f64(1.0 / hz);
        }

        let ctx = softbuffer::Context::new(Arc::clone(&win)).expect("softbuffer context");
        let surface = softbuffer::Surface::new(&ctx, Arc::clone(&win)).expect("softbuffer surface");
        let egui_winit = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &win,
            Some(win.scale_factor() as f32),
            None,
            None,
        );

        self.window = Some(win);
        self.surface = Some(surface);
        self.egui_winit = Some(egui_winit);
        self.needs_repaint = true;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let WindowEvent::ModifiersChanged(m) = event {
            self.modifiers = m.state();
        }

        if matches!(
            event,
            WindowEvent::MouseWheel { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::KeyboardInput { .. }
        ) {
            self.last_interaction = Instant::now();
        }

        // Keybind recording capture
        if let (Some(action), WindowEvent::KeyboardInput { event: kev, .. }) =
            (self.recording_keybind, &event)
        {
            if kev.state == ElementState::Pressed {
                if let PhysicalKey::Code(code) = kev.physical_key {
                    if code == KeyCode::Escape {
                        self.recording_keybind = None;
                    } else if let Some(combo) = winit_key_to_combo(
                        code,
                        self.modifiers.control_key(),
                        self.modifiers.alt_key(),
                        self.modifiers.shift_key(),
                        self.modifiers.super_key(),
                    ) {
                        self.settings.keybinds.insert(
                            action,
                            crate::config::KeybindEntry {
                                enabled: true,
                                combo: Some(combo),
                            },
                        );
                        self.recording_keybind = None;
                        self.hotkeys.apply(self.settings.global_keybinds_enabled, &self.settings.keybinds);
                        self.save_settings();
                    }
                    self.needs_repaint = true;
                    return;
                }
            }
        }

        let consumed = if let (Some(ew), Some(win)) = (self.egui_winit.as_mut(), self.window.as_ref()) {
            let resp = ew.on_window_event(win, &event);
            if resp.repaint || matches!(event, WindowEvent::CursorMoved { .. } | WindowEvent::MouseWheel { .. }) {
                self.needs_repaint = true;
                if matches!(event, WindowEvent::MouseWheel { .. })
                    && self.window_visible
                    && self.last_render.elapsed() >= self.display_frame_interval
                {
                    win.request_redraw();
                }
            }
            resp.consumed
        } else {
            false
        };

        match event {
            WindowEvent::DroppedFile(path) => {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v")
                    || self.upload_draft.open
                {
                    self.load_upload_video_path(path);
                }
            }
            WindowEvent::CloseRequested => {
                self.save_settings();
                if self.settings.minimize_to_tray {
                    if let Some(ref w) = self.window {
                        w.set_visible(false);
                        self.window_visible = false;
                    }
                } else {
                    self.pip.close();
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(ns) => {
                if ns.width > 0 && ns.height > 0 {
                    let mut should_pop_pip = false;
                    if let Some(ref w) = self.window {
                        if w.is_minimized() == Some(true)
                            && self.settings.pip.auto_enter_pip_on_minimize
                            && self.current_video.is_some()
                            && !self.pip.is_open()
                        {
                            should_pop_pip = true;
                        }
                        if !self.fullscreen {
                            let is_max = w.is_maximized();
                            self.settings.window_maximized = is_max;
                            if !is_max {
                                let sc = w.scale_factor();
                                self.settings.window_width = (ns.width as f64 / sc).round() as u32;
                                self.settings.window_height = (ns.height as f64 / sc).round() as u32;
                            }
                        }
                    }
                    if should_pop_pip {
                        self.toggle_pip();
                    }
                    let (tw, th, _) = self.compute_target_video_dims_and_auto_h();
                    self.video.set_target_dimensions(tw, th);
                }
                self.needs_repaint = true;
            }
            WindowEvent::KeyboardInput { event: kev, .. }
                if !consumed && kev.state == ElementState::Pressed =>
            {
                if !self.egui_ctx.wants_keyboard_input() {
                    if let PhysicalKey::Code(code) = kev.physical_key {
                        match code {
                            KeyCode::Space | KeyCode::KeyK => {
                                if self.awaiting_video_first_frame.is_none() {
                                    let was_playing = self.audio.is_playing();
                                    self.audio.toggle_play_pause();
                                    self.show_osd(if was_playing { "Paused" } else { "Playing" });
                                }
                            }
                            KeyCode::KeyJ => {
                                self.handle_keybind_action(KeybindAction::SeekBackward);
                                self.show_osd("-10s");
                            }
                            KeyCode::KeyL => {
                                self.handle_keybind_action(KeybindAction::SeekForward);
                                self.show_osd("+10s");
                            }
                            KeyCode::KeyN if self.modifiers.shift_key() => {
                                self.play_next_related();
                                self.show_osd("Next video");
                            }
                            KeyCode::KeyP if self.modifiers.shift_key() => {
                                self.handle_keybind_action(KeybindAction::PrevVideo);
                                self.show_osd("Previous video");
                            }
                            KeyCode::Comma if self.modifiers.shift_key() => {
                                let speeds = [0.25_f32, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
                                let cur = self.settings.playback_speed;
                                let next = speeds.iter().rev().copied().find(|&s| s < cur - 0.01).unwrap_or(0.25);
                                self.apply_intents(vec![UiIntent::SetPlaybackSpeed(next)]);
                                self.show_osd(format!("{next:.2}x"));
                            }
                            KeyCode::Period if self.modifiers.shift_key() => {
                                let speeds = [0.25_f32, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
                                let cur = self.settings.playback_speed;
                                let next = speeds.iter().copied().find(|&s| s > cur + 0.01).unwrap_or(2.0);
                                self.apply_intents(vec![UiIntent::SetPlaybackSpeed(next)]);
                                self.show_osd(format!("{next:.2}x"));
                            }
                            KeyCode::Comma if self.current_video.is_some() => {
                                let t = (self.audio.position_secs() - 0.25).max(0.0);
                                self.audio.seek_secs(t);
                            }
                            KeyCode::Period if self.current_video.is_some() => {
                                let t = (self.audio.position_secs() + 0.25).min(self.audio.duration_secs().max(0.0));
                                self.audio.seek_secs(t);
                            }
                            KeyCode::ArrowUp if self.active_page == NavPage::Shorts => {
                                self.apply_intents(vec![UiIntent::ShortsStep(-1)]);
                            }
                            KeyCode::ArrowDown if self.active_page == NavPage::Shorts => {
                                self.apply_intents(vec![UiIntent::ShortsStep(1)]);
                            }
                            KeyCode::ArrowUp if self.active_page == NavPage::Watch || self.fullscreen => {
                                self.handle_keybind_action(KeybindAction::VolumeUp);
                                self.show_osd(format!("{}%", (self.settings.volume * 100.0).round() as u32));
                            }
                            KeyCode::ArrowDown if self.active_page == NavPage::Watch || self.fullscreen => {
                                self.handle_keybind_action(KeybindAction::VolumeDown);
                                self.show_osd(format!("{}%", (self.settings.volume * 100.0).round() as u32));
                            }
                            KeyCode::ArrowLeft if self.modifiers.alt_key() => {
                                if let Some(prev) = self.nav_history.pop() {
                                    if self.active_page == NavPage::Shorts && prev != NavPage::Shorts {
                                        self.media_req_counter += 1;
                                        self.awaiting_video_first_frame = None;
                                        self.video_loading = false;
                                        self.audio.stop();
                                        self.video.stop();
                                        self.audio.set_looping(false);
                                        self.shorts_comments_open = false;
                                    } else if prev == NavPage::Shorts {
                                        self.audio.set_looping(true);
                                    }
                                    self.active_page = prev;
                                }
                            }
                            KeyCode::ArrowLeft => {
                                let t = (self.audio.position_secs() - 5.0).max(0.0);
                                self.audio.seek_secs(t);
                                self.show_osd("-5s");
                            }
                            KeyCode::ArrowRight => {
                                let t = (self.audio.position_secs() + 5.0).min(self.audio.duration_secs().max(0.0));
                                self.audio.seek_secs(t);
                                self.show_osd("+5s");
                            }
                            KeyCode::Digit0
                            | KeyCode::Digit1
                            | KeyCode::Digit2
                            | KeyCode::Digit3
                            | KeyCode::Digit4
                            | KeyCode::Digit5
                            | KeyCode::Digit6
                            | KeyCode::Digit7
                            | KeyCode::Digit8
                            | KeyCode::Digit9
                                if self.current_video.is_some() =>
                            {
                                let pct = match code {
                                    KeyCode::Digit0 => 0.0,
                                    KeyCode::Digit1 => 0.1,
                                    KeyCode::Digit2 => 0.2,
                                    KeyCode::Digit3 => 0.3,
                                    KeyCode::Digit4 => 0.4,
                                    KeyCode::Digit5 => 0.5,
                                    KeyCode::Digit6 => 0.6,
                                    KeyCode::Digit7 => 0.7,
                                    KeyCode::Digit8 => 0.8,
                                    _ => 0.9,
                                };
                                let dur = self.audio.duration_secs().max(0.0);
                                if dur > 1.0 {
                                    self.audio.seek_secs(dur * pct);
                                }
                            }
                            KeyCode::KeyM => {
                                self.handle_keybind_action(KeybindAction::MuteToggle);
                                self.show_osd(if self.settings.muted { "Muted" } else { "Unmuted" });
                            }
                            KeyCode::KeyF if !self.modifiers.control_key() && self.current_video.is_some() => {
                                let next = !self.fullscreen;
                                self.set_fullscreen(next);
                            }
                            KeyCode::KeyT if self.active_page == NavPage::Watch => {
                                self.settings.theater_mode = !self.settings.theater_mode;
                                self.save_settings();
                            }
                            KeyCode::KeyI if self.current_video.is_some() => self.toggle_pip(),
                            KeyCode::Slash => {
                                self.focus_search_next = true;
                            }
                            KeyCode::Escape => {
                                if self.player_menu_open {
                                    self.player_menu_open = false;
                                } else if self.watch_drawer_open {
                                    self.watch_drawer_open = false;
                                } else if self.account_menu_open {
                                    self.account_menu_open = false;
                                } else if self.share_modal.is_some() {
                                    self.share_modal = None;
                                } else if self.channel_about_open {
                                    self.channel_about_open = false;
                                } else if self.fullscreen {
                                    self.set_fullscreen(false);
                                }
                            }
                            _ => {}
                        }
                        self.needs_repaint = true;
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                if self.window_visible {
                    // Pull any newly decoded frame right before painting for zero extra-frame latency!
                    if self.video.poll_texture(&self.egui_ctx) {
                        if self.awaiting_video_first_frame.take().is_some() {
                            self.video_loading = false;
                            self.audio.play();
                            let sync_ms = (self.audio.position_secs().max(0.0) * 1000.0) as u64;
                            self.video.sync_audio_clock(sync_ms, true);
                        }
                        if self.pip.is_open() {
                            if let Some(frame) = self.video.latest_shared_frame() {
                                self.pip.push_frame(frame);
                            }
                        }
                    }
                    self.render_frame();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.poll_background_events();
        if self.should_exit {
            self.pip.close();
            self.save_settings();
            event_loop.exit();
            return;
        }
        if let Some((_, at)) = self.status_toast {
            if at.elapsed() >= Duration::from_secs(3) {
                self.status_toast = None;
                self.needs_repaint = true;
            }
        }

        let recently_interacting = self.last_interaction.elapsed() < Duration::from_millis(220);
        let is_animating_ui = self.shorts_slide_started.is_some();
        let is_video_active = self.video.is_active() || self.video_loading || is_animating_ui;
        let egui_due = self.next_egui_repaint.map(|t| Instant::now() >= t).unwrap_or(false);
        let elapsed = self.last_render.elapsed();
        if self.window_visible {
            let frame_ready = elapsed + Duration::from_millis(1) >= self.display_frame_interval;
            if self.needs_repaint || ((egui_due || is_animating_ui) && frame_ready) {
                if let Some(ref win) = self.window {
                    win.request_redraw();
                }
            }
        }

        let wake = if self.video_loading || self.awaiting_video_first_frame.is_some() {
            Duration::from_millis(2)
        } else if self.needs_repaint || is_video_active || recently_interacting || egui_due {
            self.display_frame_interval
                .saturating_sub(elapsed)
                .max(Duration::from_millis(1))
        } else if !self.window_visible {
            Duration::from_millis(80)
        } else if let Some(next_at) = self.next_egui_repaint {
            next_at
                .saturating_duration_since(Instant::now())
                .clamp(self.display_frame_interval, Duration::from_millis(60))
        } else {
            Duration::from_millis(60)
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wake));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_sidebar_contents(
    ui: &mut egui::Ui,
    active_page: NavPage,
    collapsed: bool,
    you_expanded: &mut bool,
    subs_expanded: &mut bool,
    subscriptions_list: &[SubscriptionChannel],
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    ScrollArea::vertical()
        .id_salt(("yt_sidebar_scroll", collapsed))
        .drag_to_scroll(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if sidebar_item(ui, Icon::Home, "Home", active_page == NavPage::Home, collapsed) {
                intents.push(UiIntent::GoToPage(NavPage::Home));
            }
            if sidebar_item(ui, Icon::Shorts, "Shorts", active_page == NavPage::Shorts, collapsed) {
                intents.push(UiIntent::GoToPage(NavPage::Shorts));
            }
            if sidebar_item(ui, Icon::Subscriptions, "Subscriptions", active_page == NavPage::Subscriptions, collapsed) {
                intents.push(UiIntent::GoToPage(NavPage::Subscriptions));
            }

            if !collapsed {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                // Collapsible "You" section header (matching 2026 desktop youtube.com!)
                let (yr, yresp) = ui.allocate_exact_size(vec2(216.0, 38.0), Sense::click());
                if yresp.hovered() {
                    ui.painter().rect_filled(yr, CornerRadius::same(10), Color32::from_rgb(39, 39, 39));
                }
                icons::paint_icon(ui.painter(), pos2(yr.left() + 22.0, yr.center().y), 18.0, Icon::Account, TEXT_PRIMARY);
                ui.painter().text(
                    pos2(yr.left() + 52.0, yr.center().y),
                    egui::Align2::LEFT_CENTER,
                    "You",
                    egui::FontId::proportional(14.5),
                    TEXT_PRIMARY,
                );
                icons::paint_icon(
                    ui.painter(),
                    pos2(yr.right() - 18.0, yr.center().y),
                    12.0,
                    if *you_expanded { Icon::ChevronUp } else { Icon::ChevronDown },
                    Color32::from_rgb(170, 170, 170),
                );
                if yresp.clicked() {
                    *you_expanded = !*you_expanded;
                }

                if *you_expanded {
                    if sidebar_item(ui, Icon::History, "History", active_page == NavPage::History, false) {
                        intents.push(UiIntent::GoToPage(NavPage::History));
                    }
                    if sidebar_item(ui, Icon::WatchLater, "Watch later", active_page == NavPage::WatchLater, false) {
                        intents.push(UiIntent::GoToPage(NavPage::WatchLater));
                    }
                    if sidebar_item(ui, Icon::ThumbUp, "Liked videos", active_page == NavPage::Liked, false) {
                        intents.push(UiIntent::GoToPage(NavPage::Liked));
                    }
                    if sidebar_item(ui, Icon::Downloads, "Downloads", active_page == NavPage::Downloads, false) {
                        intents.push(UiIntent::GoToPage(NavPage::Downloads));
                    }
                }

                if !subscriptions_list.is_empty() {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new("Subscriptions").size(14.5).strong().color(TEXT_PRIMARY));
                    });
                    ui.add_space(4.0);
                    let max_shown = if *subs_expanded { subscriptions_list.len() } else { 7.min(subscriptions_list.len()) };
                    for sub in &subscriptions_list[..max_shown] {
                        let (sr, sresp) = ui.allocate_exact_size(vec2(216.0, 38.0), Sense::click());
                        if sresp.hovered() {
                            ui.painter().rect_filled(sr, CornerRadius::same(10), Color32::from_rgb(39, 39, 39));
                        }
                        let av = images.get_or_load_row(None, sub.avatar_url.as_deref());
                        let av_r = Rect::from_center_size(pos2(sr.left() + 24.0, sr.center().y), vec2(24.0, 24.0));
                        if let Some(t) = av {
                            egui::Image::new((t.id(), vec2(24.0, 24.0)))
                                .corner_radius(CornerRadius::same(12))
                                .paint_at(ui, av_r);
                        } else {
                            ui.painter().circle_filled(av_r.center(), 12.0, Color32::from_rgb(56, 56, 56));
                            let ch = sub.name.chars().next().unwrap_or('C').to_ascii_uppercase().to_string();
                            ui.painter().text(av_r.center(), egui::Align2::CENTER_CENTER, ch, egui::FontId::proportional(11.0), Color32::WHITE);
                        }
                        let max_name_chars = if sub.has_new_content { 18 } else { 21 };
                        let disp: String = if sub.name.chars().count() > max_name_chars {
                            format!("{}…", sub.name.chars().take(max_name_chars - 1).collect::<String>())
                        } else {
                            sub.name.clone()
                        };
                        ui.painter().text(
                            pos2(sr.left() + 46.0, sr.center().y),
                            egui::Align2::LEFT_CENTER,
                            &disp,
                            egui::FontId::proportional(13.5),
                            TEXT_PRIMARY,
                        );
                        if sub.has_new_content {
                            ui.painter().circle_filled(pos2(sr.right() - 12.0, sr.center().y), 2.5, GREEN_OK);
                        }
                        if sresp.clicked() {
                            intents.push(UiIntent::OpenChannel(sub.channel_id.clone()));
                        }
                    }
                    if subscriptions_list.len() > 7 {
                        let (mr, mresp) = ui.allocate_exact_size(vec2(216.0, 38.0), Sense::click());
                        if mresp.hovered() {
                            ui.painter().rect_filled(mr, CornerRadius::same(10), Color32::from_rgb(39, 39, 39));
                        }
                        icons::paint_icon(
                            ui.painter(),
                            pos2(mr.left() + 22.0, mr.center().y),
                            13.0,
                            if *subs_expanded { Icon::ChevronUp } else { Icon::ChevronDown },
                            TEXT_PRIMARY,
                        );
                        ui.painter().text(
                            pos2(mr.left() + 52.0, mr.center().y),
                            egui::Align2::LEFT_CENTER,
                            if *subs_expanded { "Show less" } else { "Show more" },
                            egui::FontId::proportional(13.5),
                            TEXT_PRIMARY,
                        );
                        if mresp.clicked() {
                            *subs_expanded = !*subs_expanded;
                        }
                    }
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Explore").size(14.5).strong().color(TEXT_PRIMARY));
                });
                ui.add_space(4.0);
                if sidebar_item(ui, Icon::Trending, "Trending", active_page == NavPage::Trending, false) {
                    intents.push(UiIntent::GoToPage(NavPage::Trending));
                }
                if sidebar_item(ui, Icon::Gaming, "Gaming", active_page == NavPage::Gaming, false) {
                    intents.push(UiIntent::GoToPage(NavPage::Gaming));
                }
                if sidebar_item(ui, Icon::Music, "Music", active_page == NavPage::Music, false) {
                    intents.push(UiIntent::GoToPage(NavPage::Music));
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                if sidebar_item(ui, Icon::Settings, "Settings", active_page == NavPage::Settings, false) {
                    intents.push(UiIntent::GoToPage(NavPage::Settings));
                }
            } else if sidebar_item(ui, Icon::Account, "You", active_page == NavPage::History || active_page == NavPage::Downloads, true) {
                intents.push(UiIntent::GoToPage(NavPage::History));
            }
        });
}

#[cfg(windows)]
fn apply_win32_dark_chrome(window: &Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(h) = window.window_handle() {
        if let RawWindowHandle::Win32(w32) = h.as_raw() {
            let hwnd = w32.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            let dark: i32 = 1;
            unsafe {
                windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                    hwnd,
                    20, // DWMWA_USE_IMMERSIVE_DARK_MODE
                    &dark as *const _ as *const _,
                    std::mem::size_of::<i32>() as u32,
                );
            }
        }
    }
}

/// Generates a crisp 64x64 YouTube red rounded-rectangle play-button icon for the taskbar & titlebar.
fn create_youtube_window_icon() -> Option<winit::window::Icon> {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
    let size = 64u32;
    let mut pm = Pixmap::new(size, size)?;
    let mut red = Paint::default();
    red.set_color(Color::from_rgba8(255, 0, 51, 255));
    red.anti_alias = true;

    // Rounded YouTube badge (x: 4..60, y: 12..52, radius: 11)
    let (l, t, r, b, rad) = (4.0_f32, 12.0_f32, 60.0_f32, 52.0_f32, 11.0_f32);
    let mut pb = PathBuilder::new();
    pb.move_to(l + rad, t);
    pb.line_to(r - rad, t);
    pb.quad_to(r, t, r, t + rad);
    pb.line_to(r, b - rad);
    pb.quad_to(r, b, r - rad, b);
    pb.line_to(l + rad, b);
    pb.quad_to(l, b, l, b - rad);
    pb.line_to(l, t + rad);
    pb.quad_to(l, t, l + rad, t);
    pb.close();
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, &red, FillRule::Winding, Transform::identity(), None);
    }

    // Crisp white centered play triangle
    let mut white = Paint::default();
    white.set_color(Color::WHITE);
    white.anti_alias = true;
    let mut tri = PathBuilder::new();
    tri.move_to(26.0, 22.0);
    tri.line_to(44.0, 32.0);
    tri.line_to(26.0, 42.0);
    tri.close();
    if let Some(path) = tri.finish() {
        pm.fill_path(&path, &white, FillRule::Winding, Transform::identity(), None);
    }

    // Un-premultiply RGBA for winit::window::Icon
    let mut rgba = pm.data().to_vec();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255) / a).min(255) as u8;
        }
    }
    winit::window::Icon::from_rgba(rgba, size, size).ok()
}
