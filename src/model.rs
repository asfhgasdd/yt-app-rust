#![allow(dead_code)]
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Core representation of a YouTube video (Home grid, Search, Watch page, Subscriptions, Shorts, Offline).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VideoItem {
    pub video_id: String,
    pub title: String,
    pub channel_name: String,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub channel_avatar_url: Option<String>,
    #[serde(default)]
    pub view_count_text: Option<String>,
    #[serde(default)]
    pub published_text: Option<String>,
    #[serde(default)]
    pub duration_secs: Option<u64>,
    #[serde(default)]
    pub duration_text: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub description_snippet: Option<String>,
    #[serde(default)]
    pub is_live: bool,
    #[serde(default)]
    pub is_short: bool,
    #[serde(default)]
    pub badges: Vec<String>,
    #[serde(default)]
    pub is_liked: Option<bool>,
    #[serde(default)]
    pub is_disliked: Option<bool>,
    /// Populated when saved offline on disk.
    #[serde(default)]
    pub local_audio_path: Option<PathBuf>,
    #[serde(default)]
    pub local_video_path: Option<PathBuf>,
    #[serde(default)]
    pub local_thumb_path: Option<PathBuf>,
    #[serde(default)]
    pub file_size_bytes: Option<u64>,
}

impl VideoItem {
    pub fn duration_display(&self) -> String {
        if self.is_live {
            "LIVE".to_string()
        } else if let Some(ref text) = self.duration_text {
            if !text.is_empty() {
                return text.clone();
            }
            self.duration_secs.map(format_duration).unwrap_or_else(|| "--:--".into())
        } else if let Some(secs) = self.duration_secs {
            format_duration(secs)
        } else {
            "".to_string()
        }
    }

    pub fn meta_line(&self) -> String {
        let mut parts = Vec::with_capacity(2);
        if let Some(ref v) = self.view_count_text {
            if !v.is_empty() {
                parts.push(v.clone());
            }
        }
        if let Some(ref p) = self.published_text {
            if !p.is_empty() {
                parts.push(p.clone());
            }
        }
        parts.join(" · ")
    }

    pub fn is_offline_available(&self) -> bool {
        self.local_video_path
            .as_ref()
            .map(|p| p.exists())
            .unwrap_or(false)
            || self
                .local_audio_path
                .as_ref()
                .map(|p| p.exists())
                .unwrap_or(false)
    }
}

/// Format seconds as `m:ss` or `h:mm:ss`.
pub fn format_duration(total_secs: u64) -> String {
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// Parse `"3:45"` or `"1:02:15"` into seconds.
pub fn parse_duration_text(text: &str) -> Option<u64> {
    let parts: Vec<u64> = text
        .trim()
        .split(':')
        .map(|p| p.trim().parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    match parts.as_slice() {
        [m, s] => Some(m * 60 + s),
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedChip {
    pub label: String,
    pub token: Option<String>,
    pub is_selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeFeed {
    pub chips: Vec<FeedChip>,
    pub videos: Vec<VideoItem>,
    pub shorts: Vec<VideoItem>,
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoChapter {
    pub title: String,
    pub start_secs: f64,
    pub time_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoComment {
    #[serde(default)]
    pub comment_id: String,
    pub author: String,
    pub author_avatar_url: Option<String>,
    pub published_text: String,
    pub text: String,
    pub like_count: String,
    pub reply_count: Option<String>,
    pub is_pinned: bool,
    pub is_hearted: bool,
    #[serde(default)]
    pub is_liked: bool,
    #[serde(default)]
    pub is_disliked: bool,
    #[serde(default)]
    pub like_action: Option<String>,
    #[serde(default)]
    pub dislike_action: Option<String>,
    #[serde(default)]
    pub reply_params: Option<String>,
    #[serde(default)]
    pub replies_continuation: Option<String>,
    #[serde(default)]
    pub replies: Vec<VideoComment>,
    #[serde(default)]
    pub replies_expanded: bool,
    #[serde(default)]
    pub replies_loading: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveChatMessage {
    pub id: String,
    pub author: String,
    pub author_avatar_url: Option<String>,
    pub text: String,
    pub timestamp_text: String,
    pub is_owner: bool,
    pub is_moderator: bool,
    pub is_member: bool,
    pub superchat_amount: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchPageData {
    pub video: VideoItem,
    pub subscriber_count: Option<String>,
    pub is_subscribed: bool,
    pub like_count_text: Option<String>,
    pub date_text: Option<String>,
    pub full_description: String,
    pub chapters: Vec<VideoChapter>,
    pub related_videos: Vec<VideoItem>,
    pub related_chips: Vec<FeedChip>,
    pub comment_count_text: Option<String>,
    pub comments_continuation: Option<String>,
    #[serde(default)]
    pub create_comment_params: Option<String>,
    #[serde(default)]
    pub live_chat_continuation: Option<String>,
    #[serde(default)]
    pub live_chat_send_params: Option<String>,
    pub comments: Vec<VideoComment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UploadVisibility {
    #[default]
    Private,
    Unlisted,
    Public,
}

impl UploadVisibility {
    pub fn label(self) -> &'static str {
        match self {
            UploadVisibility::Private => "Private",
            UploadVisibility::Unlisted => "Unlisted",
            UploadVisibility::Public => "Public",
        }
    }

    pub fn api_value(self) -> &'static str {
        match self {
            UploadVisibility::Private => "PRIVATE",
            UploadVisibility::Unlisted => "UNLISTED",
            UploadVisibility::Public => "PUBLIC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UploadStep {
    #[default]
    SelectFile,
    Details,
    VideoElements,
    Checks,
    Visibility,
}

#[derive(Debug, Clone, Default)]
pub struct UploadDraft {
    pub open: bool,
    pub step: UploadStep,
    pub file_path: Option<std::path::PathBuf>,
    pub filename: String,
    pub file_size_bytes: u64,
    pub title: String,
    pub description: String,
    pub thumbnail_path: Option<std::path::PathBuf>,
    pub made_for_kids: Option<bool>,
    pub show_more_details: bool,
    pub tags: String,
    pub category: String,
    pub visibility: UploadVisibility,
    pub instant_premiere: bool,
    pub schedule_enabled: bool,
    pub schedule_date: String,
    pub uploading: bool,
    pub upload_progress: f32,
    pub upload_status: String,
    pub uploaded_video_id: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LiveStudioRail {
    #[default]
    Stream,
    Webcam,
    Manage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LiveBottomTab {
    #[default]
    StreamSettings,
    Analytics,
    StreamHealth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamLatencyMode {
    Normal,
    #[default]
    Low,
    UltraLow,
}

#[derive(Debug, Clone)]
pub struct LiveStudioState {
    pub rail: LiveStudioRail,
    pub bottom_tab: LiveBottomTab,
    pub title: String,
    pub description: String,
    pub category: String,
    pub visibility: UploadVisibility,
    pub made_for_kids: bool,
    pub stream_key: String,
    pub show_stream_key: bool,
    pub rtmp_url: String,
    pub backup_rtmp_url: String,
    pub latency: StreamLatencyMode,
    pub enable_dvr: bool,
    pub enable_auto_start: bool,
    pub enable_auto_stop: bool,
    pub added_delay: bool,
    pub is_live: bool,
    pub stream_health: String,
    pub concurrent_viewers: u64,
    pub live_likes: u64,
    pub edit_modal_open: bool,
    pub chat_messages: Vec<LiveChatMessage>,
    pub chat_draft: String,
    pub broadcast_video_id: Option<String>,
    pub status_banner: Option<String>,
}

impl Default for LiveStudioState {
    fn default() -> Self {
        Self {
            rail: LiveStudioRail::Stream,
            bottom_tab: LiveBottomTab::StreamSettings,
            title: "Live Stream".to_string(),
            description: String::new(),
            category: "Gaming".to_string(),
            visibility: UploadVisibility::Public,
            made_for_kids: false,
            stream_key: String::new(),
            show_stream_key: false,
            rtmp_url: "rtmp://a.rtmp.youtube.com/live2".to_string(),
            backup_rtmp_url: "rtmp://b.rtmp.youtube.com/live2?backup=1".to_string(),
            latency: StreamLatencyMode::Low,
            enable_dvr: true,
            enable_auto_start: true,
            enable_auto_stop: true,
            added_delay: false,
            is_live: false,
            stream_health: "No data".to_string(),
            concurrent_viewers: 0,
            live_likes: 0,
            edit_modal_open: false,
            chat_messages: Vec::new(),
            chat_draft: String::new(),
            broadcast_video_id: None,
            status_banner: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChannelTabKind {
    #[default]
    Home,
    Videos,
    Shorts,
    Live,
    Playlists,
    Posts,
    Search,
}

impl ChannelTabKind {
    pub fn label(self) -> &'static str {
        match self {
            ChannelTabKind::Home => "Home",
            ChannelTabKind::Videos => "Videos",
            ChannelTabKind::Shorts => "Shorts",
            ChannelTabKind::Live => "Live",
            ChannelTabKind::Playlists => "Playlists",
            ChannelTabKind::Posts => "Posts",
            ChannelTabKind::Search => "Search",
        }
    }

    pub fn from_title(t: &str) -> Option<Self> {
        match t.trim().to_ascii_lowercase().as_str() {
            "home" => Some(Self::Home),
            "videos" => Some(Self::Videos),
            "shorts" => Some(Self::Shorts),
            "live" => Some(Self::Live),
            "playlists" | "releases" => Some(Self::Playlists),
            "posts" | "community" => Some(Self::Posts),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelTabInfo {
    pub kind: ChannelTabKind,
    pub title: String,
    pub params: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeaturedChannel {
    pub channel_id: String,
    pub name: String,
    pub subscriber_count: Option<String>,
    pub avatar_url: Option<String>,
    pub is_subscribed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelPlaylistCard {
    pub playlist_id: String,
    pub title: String,
    pub video_count_text: String,
    pub thumbnail_url: Option<String>,
    pub updated_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelPost {
    pub post_id: String,
    pub author: String,
    pub author_avatar_url: Option<String>,
    pub published_text: String,
    pub text: String,
    pub image_url: Option<String>,
    pub like_count: String,
    pub comment_count: String,
    pub poll_choices: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelShelf {
    pub title: String,
    pub play_all_playlist_id: Option<String>,
    pub videos: Vec<VideoItem>,
    pub channels: Vec<FeaturedChannel>,
    pub posts: Vec<ChannelPost>,
    pub playlists: Vec<ChannelPlaylistCard>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistPageData {
    pub playlist_id: String,
    pub title: String,
    pub channel_name: String,
    pub channel_id: Option<String>,
    pub stats_text: String,
    pub thumbnail_url: Option<String>,
    pub videos: Vec<VideoItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelInfo {
    pub channel_id: String,
    pub name: String,
    pub handle: Option<String>,
    pub subscriber_count: Option<String>,
    pub video_count: Option<String>,
    pub description: Option<String>,
    pub links_text: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub is_subscribed: bool,
    pub tabs: Vec<ChannelTabInfo>,
    pub active_tab: ChannelTabKind,
    pub sort_chips: Vec<FeedChip>,
    pub home_shelves: Vec<ChannelShelf>,
    pub videos: Vec<VideoItem>,
    pub shorts: Vec<VideoItem>,
    pub live_videos: Vec<VideoItem>,
    pub playlists: Vec<ChannelPlaylistCard>,
    pub posts: Vec<ChannelPost>,
    pub search_results: Vec<VideoItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionChannel {
    pub channel_id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub has_new_content: bool,
    #[serde(default)]
    pub subscriber_count: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SearchFilter {
    #[default]
    All,
    Shorts,
    Videos,
    Channels,
    Playlists,
    Live,
    Uhd4k,
    Hdr,
}

impl SearchFilter {
    pub fn label(self) -> &'static str {
        match self {
            SearchFilter::All => "All",
            SearchFilter::Shorts => "Shorts",
            SearchFilter::Videos => "Videos",
            SearchFilter::Channels => "Channels",
            SearchFilter::Playlists => "Playlists",
            SearchFilter::Live => "Live",
            SearchFilter::Uhd4k => "4K",
            SearchFilter::Hdr => "HDR",
        }
    }

    pub fn yt_params(self) -> Option<&'static str> {
        match self {
            SearchFilter::All => None,
            SearchFilter::Shorts => Some("EgIYAQ%3D%3D"),
            SearchFilter::Videos => Some("EgIQAQ%3D%3D"),
            SearchFilter::Channels => Some("EgIQAg%3D%3D"),
            SearchFilter::Playlists => Some("EgIQAw%3D%3D"),
            SearchFilter::Live => Some("EgJAAQ%3D%3D"),
            SearchFilter::Uhd4k => Some("EgJwAQ%3D%3D"),
            SearchFilter::Hdr => Some("EgPIAQE%3D"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResults {
    pub query: String,
    pub videos: Vec<VideoItem>,
    #[serde(default)]
    pub shorts: Vec<VideoItem>,
    pub channels: Vec<SubscriptionChannel>,
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchSuggestions {
    pub query: String,
    pub queries: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountInfo {
    pub name: String,
    pub handle: Option<String>,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
    pub auth_user_index: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AudioQuality {
    #[default]
    High,
    Medium,
    Low,
}

impl AudioQuality {
    pub fn label(self) -> &'static str {
        match self {
            AudioQuality::High => "High (Opus 160 kbps / AAC)",
            AudioQuality::Medium => "Medium (128 kbps AAC)",
            AudioQuality::Low => "Low / Data Saver",
        }
    }
}

/// Complete YouTube resolution selector — ALL resolutions YouTube supports, including 1080p Premium & 8K!
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VideoQuality {
    /// Smart Auto: adapts to viewport & PiP window size relative to display size + upscaling!
    #[default]
    Auto,
    Uhd4320p,
    Uhd2160p,
    Qhd1440p,
    Fhd1080pPremium,
    Fhd1080p,
    Hd720p,
    Sd480p,
    Sd360p,
    Sd240p,
    Sd144p,
}

impl VideoQuality {
    pub const ALL_MANUAL: &'static [VideoQuality] = &[
        VideoQuality::Uhd4320p,
        VideoQuality::Uhd2160p,
        VideoQuality::Qhd1440p,
        VideoQuality::Fhd1080pPremium,
        VideoQuality::Fhd1080p,
        VideoQuality::Hd720p,
        VideoQuality::Sd480p,
        VideoQuality::Sd360p,
        VideoQuality::Sd240p,
        VideoQuality::Sd144p,
    ];

    pub fn target_height(self) -> u32 {
        match self {
            VideoQuality::Auto | VideoQuality::Uhd4320p => 4320,
            VideoQuality::Uhd2160p => 2160,
            VideoQuality::Qhd1440p => 1440,
            VideoQuality::Fhd1080pPremium | VideoQuality::Fhd1080p => 1080,
            VideoQuality::Hd720p => 720,
            VideoQuality::Sd480p => 480,
            VideoQuality::Sd360p => 360,
            VideoQuality::Sd240p => 240,
            VideoQuality::Sd144p => 144,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VideoQuality::Auto => "Auto (Smart Viewport / PiP)",
            VideoQuality::Uhd4320p => "4320p 8K",
            VideoQuality::Uhd2160p => "2160p 4K",
            VideoQuality::Qhd1440p => "1440p HD",
            VideoQuality::Fhd1080pPremium => "1080p Premium (Enhanced bitrate)",
            VideoQuality::Fhd1080p => "1080p HD",
            VideoQuality::Hd720p => "720p HD",
            VideoQuality::Sd480p => "480p",
            VideoQuality::Sd360p => "360p",
            VideoQuality::Sd240p => "240p",
            VideoQuality::Sd144p => "144p",
        }
    }

    pub fn short_badge(height: u32, is_premium: bool, is_hdr: bool) -> String {
        let base = match height {
            4000.. => "8K",
            2000..=3999 => "4K",
            1400..=1999 => "1440p",
            1000..=1399 => {
                if is_premium {
                    "1080p+"
                } else {
                    "1080p"
                }
            }
            700..=999 => "720p",
            450..=699 => "480p",
            340..=449 => "360p",
            220..=339 => "240p",
            _ => "144p",
        };
        if is_hdr {
            format!("{base} HDR")
        } else {
            base.to_string()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VideoCodec {
    #[default]
    Av1,
    Vp9,
    H264,
}

impl VideoCodec {
    pub fn label(self) -> &'static str {
        match self {
            VideoCodec::Av1 => "AV1",
            VideoCodec::Vp9 => "VP9",
            VideoCodec::H264 => "H.264",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CodecPreference {
    /// Prefer AV1 -> VP9 -> H.264 for best bitrate efficiency & modern hardware decode.
    #[default]
    AutoEfficient,
    PreferAv1,
    PreferVp9,
    PreferH264,
}

impl CodecPreference {
    pub fn label(self) -> &'static str {
        match self {
            CodecPreference::AutoEfficient => "Auto (AV1 / VP9 / H.264)",
            CodecPreference::PreferAv1 => "Prefer AV1 (Lowest bandwidth)",
            CodecPreference::PreferVp9 => "Prefer VP9 (4K/HDR)",
            CodecPreference::PreferH264 => "Prefer H.264 (Lowest latency)",
        }
    }
}

/// Toggleable video upscaling modes — exposed right inside the Quality Selector menu!
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UpscaleMode {
    /// Automatically selects NVIDIA VSR on RTX, Intel VSR on Intel iGPU, or FidelityFX CAS on AMD/all GPUs.
    #[default]
    Auto,
    Off,
    NvidiaVsr,
    IntelVsr,
    FidelityFxCas,
    SharpLanczos,
}

impl UpscaleMode {
    pub fn label(self) -> &'static str {
        match self {
            UpscaleMode::Auto => "Auto (VSR / CAS)",
            UpscaleMode::Off => "Off",
            UpscaleMode::NvidiaVsr => "NVIDIA RTX VSR",
            UpscaleMode::IntelVsr => "Intel VSR",
            UpscaleMode::FidelityFxCas => "AMD FidelityFX CAS",
            UpscaleMode::SharpLanczos => "Sharp Lanczos3",
        }
    }

    pub fn is_enabled(self) -> bool {
        self != UpscaleMode::Off
    }
}

/// HDR handling mode (toggleable in Quality Selector menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HdrMode {
    /// Automatically uses HDR10 PQ streams + ACES/BT.2390 tone-mapping or RTX Video HDR when available.
    #[default]
    Auto,
    NvidiaRtxHdr,
    Hdr10ToneMap,
    Off,
}

impl HdrMode {
    pub fn label(self) -> &'static str {
        match self {
            HdrMode::Auto => "Auto (HDR10 / RTX HDR)",
            HdrMode::NvidiaRtxHdr => "NVIDIA RTX Video HDR",
            HdrMode::Hdr10ToneMap => "HDR10 Perceptual Tone-Map",
            HdrMode::Off => "Off (SDR)",
        }
    }
}

/// Decode device selection — Auto mode dynamically protects gaming FPS!
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DecodeMode {
    /// Auto-detects active games: offloads decode to iGPU + Intel E-cores / AMD non-X3D CCD while gaming!
    #[default]
    AutoGamingAware,
    PreferIgpu,
    PreferDgpu,
    CpuEfficiency,
}

impl DecodeMode {
    pub fn label(self) -> &'static str {
        match self {
            DecodeMode::AutoGamingAware => "Auto (Gaming-Aware)",
            DecodeMode::PreferIgpu => "Integrated GPU (iGPU / QuickSync / VCN)",
            DecodeMode::PreferDgpu => "Discrete GPU (RTX / Radeon)",
            DecodeMode::CpuEfficiency => "CPU Efficiency Cores (0 MB VRAM)",
        }
    }
}

/// Resolved audio stream returned by Innertube player.
#[derive(Debug, Clone)]
pub struct ResolvedStream {
    pub url: String,
    pub mime_type: String,
    pub itag: u32,
    pub bitrate: u64,
    pub content_length: Option<u64>,
    pub duration_ms: Option<u64>,
    pub loudness_db: Option<f32>,
    pub user_agent: String,
    pub extension: String,
}

/// Resolved video stream (supports 144p–8K, 1080p Premium, HDR10, AV1/VP9/H.264).
#[derive(Debug, Clone)]
pub struct ResolvedVideoStream {
    pub url: String,
    pub user_agent: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u64,
    pub itag: u32,
    pub codec: VideoCodec,
    pub is_hdr: bool,
    pub is_premium_bitrate: bool,
    pub quality_label: String,
    pub content_length: Option<u64>,
}

impl ResolvedVideoStream {
    pub fn badge(&self) -> String {
        let base = VideoQuality::short_badge(self.height, self.is_premium_bitrate, self.is_hdr);
        if self.fps >= 50 && !base.contains("60") {
            format!("{base}60")
        } else {
            base
        }
    }
}

/// Single resolution level inside YouTube's `playerStoryboardSpecRenderer.spec` sprite sheets.
#[derive(Debug, Clone)]
pub struct StoryboardLevel {
    pub base_url: String,
    pub level_idx: usize,
    pub frame_w: u32,
    pub frame_h: u32,
    pub frame_count: u32,
    pub cols: u32,
    pub rows: u32,
    pub interval_ms: u64,
    pub name: String,
    pub sigh: String,
}

/// Parsed YouTube timeline scrubbing storyboard specification (powers 1:1 `160x90` hover previews!).
#[derive(Debug, Clone)]
pub struct StoryboardSpec {
    pub levels: Vec<StoryboardLevel>,
}

impl StoryboardSpec {
    /// Parse YouTube's official `storyboards.playerStoryboardSpecRenderer.spec` string:
    /// `base_url|w#h#count#cols#rows#interval_ms#name#sigh|...`
    pub fn parse(spec: &str) -> Option<Self> {
        let mut parts = spec.split('|');
        let base_url = parts.next()?.trim().to_string();
        if !base_url.starts_with("http") {
            return None;
        }
        let mut levels = Vec::new();
        for (idx, seg) in parts.enumerate() {
            let fields: Vec<&str> = seg.split('#').collect();
            if fields.len() < 8 {
                continue;
            }
            let frame_w = fields[0].parse::<u32>().unwrap_or(0);
            let frame_h = fields[1].parse::<u32>().unwrap_or(0);
            let frame_count = fields[2].parse::<u32>().unwrap_or(0);
            let cols = fields[3].parse::<u32>().unwrap_or(0);
            let rows = fields[4].parse::<u32>().unwrap_or(0);
            let interval_ms = fields[5].parse::<u64>().unwrap_or(0);
            let name = fields[6].to_string();
            let sigh = fields[7].to_string();
            if frame_w >= 48 && frame_h >= 27 && frame_count > 0 && cols > 0 && rows > 0 && !sigh.is_empty() {
                levels.push(StoryboardLevel {
                    base_url: base_url.clone(),
                    level_idx: idx,
                    frame_w,
                    frame_h,
                    frame_count,
                    cols,
                    rows,
                    interval_ms,
                    name,
                    sigh,
                });
            }
        }
        if levels.is_empty() {
            None
        } else {
            Some(Self { levels })
        }
    }

    /// Resolve the sprite sheet URL and exact normalized UV rectangle `[u0, v0, u1, v1]`
    /// for scrubbing at `secs` seconds into a video of `duration_secs`.
    pub fn frame_for_secs(&self, secs: f64, duration_secs: f64) -> Option<(String, [f32; 4])> {
        // Pick the crispest ~160x90 (or highest-res <= 320w) storyboard level
        let lvl = self
            .levels
            .iter()
            .filter(|l| l.frame_w <= 320)
            .max_by_key(|l| l.frame_w)
            .or_else(|| self.levels.last())?;

        let frame_idx = if lvl.interval_ms > 0 {
            ((secs.max(0.0) * 1000.0) / lvl.interval_ms as f64).floor() as u32
        } else if duration_secs > 0.1 {
            ((secs / duration_secs).clamp(0.0, 1.0) * (lvl.frame_count.saturating_sub(1)) as f64)
                .round() as u32
        } else {
            0
        }
        .min(lvl.frame_count.saturating_sub(1));

        let per_sheet = (lvl.cols * lvl.rows).max(1);
        let sheet_idx = frame_idx / per_sheet;
        let cell = frame_idx % per_sheet;
        let row = cell / lvl.cols;
        let col = cell % lvl.cols;

        let n_part = lvl.name.replace("$M", &sheet_idx.to_string());
        let mut url = lvl
            .base_url
            .replace("$L", &lvl.level_idx.to_string())
            .replace("$N", &n_part);
        let sep = if url.contains('?') { '&' } else { '?' };
        url.push_str(&format!("{sep}sigh={}", lvl.sigh));

        // On the final partial sheet, YouTube still packs `cols` wide, while rows may be fewer
        let remaining_frames = lvl.frame_count.saturating_sub(sheet_idx * per_sheet);
        let sheet_rows = remaining_frames.div_ceil(lvl.cols).clamp(1, lvl.rows);

        let u0 = col as f32 / lvl.cols as f32;
        let u1 = (col + 1) as f32 / lvl.cols as f32;
        let v0 = row as f32 / sheet_rows as f32;
        let v1 = (row + 1) as f32 / sheet_rows as f32;
        Some((url, [u0, v0, u1, v1]))
    }
}

/// All playable video streams for a YouTube video, ranked for instant quality/PiP/HDR switching.
#[derive(Debug, Clone)]
pub struct VideoStreamBundle {
    pub streams: Vec<ResolvedVideoStream>,
    pub storyboard: Option<StoryboardSpec>,
    pub playback_tracking_url: Option<String>,
}

impl VideoStreamBundle {
    /// Compute the optimal target height for `VideoQuality::Auto` based on viewport/PiP pixel height
    /// relative to display size, gaming state, and whether AI/shader upscaling is enabled!
    pub fn compute_auto_target_height(
        viewport_phys_h: u32,
        display_phys_h: u32,
        is_pip: bool,
        upscaling_enabled: bool,
        is_gaming: bool,
    ) -> u32 {
        if is_pip {
            let ratio = viewport_phys_h as f32 / display_phys_h.max(720) as f32;
            // PiP relative to display size:
            // Tiny PiP (<22% of screen height) -> 360p (with VSR/CAS upscale looks razor sharp at 1/16 bandwidth!)
            // Compact PiP (22%-34%) -> 480p (or 720p if upscaling is off)
            // Medium PiP (34%-52%) -> 720p (or 1080p if upscaling is off & not gaming)
            // Large PiP (>52%) -> 1080p (or 1440p on 4K display)
            let raw = if ratio < 0.22 || viewport_phys_h <= 260 {
                if upscaling_enabled { 360 } else { 480 }
            } else if ratio < 0.34 || viewport_phys_h <= 400 {
                if upscaling_enabled { 480 } else { 720 }
            } else if ratio < 0.52 || viewport_phys_h <= 620 {
                if upscaling_enabled || is_gaming { 720 } else { 1080 }
            } else if viewport_phys_h >= 1200 && !is_gaming {
                1440
            } else {
                1080
            };
            return raw;
        }

        // Main window / Fullscreen Auto: match display/viewport cleanly (up to 4K/8K!)
        if viewport_phys_h >= 2000 {
            if is_gaming { 1440 } else { 2160 }
        } else if viewport_phys_h >= 1300 {
            1440
        } else if viewport_phys_h >= 900 {
            1080
        } else if viewport_phys_h >= 600 {
            if upscaling_enabled && is_gaming { 720 } else { 1080 }
        } else {
            720
        }
    }

    /// Select ranked playback candidates honoring requested quality (including 1080p Premium!),
    /// HDR preference, and codec preference (AV1 / VP9 / H.264).
    pub fn ordered_candidates(
        &self,
        quality: VideoQuality,
        auto_target_h: u32,
        prefer_hdr: bool,
        codec_pref: CodecPreference,
        av1_hw_supported: bool,
    ) -> Vec<ResolvedVideoStream> {
        let target_h = match quality {
            VideoQuality::Auto => auto_target_h,
            q => q.target_height(),
        };
        let want_premium = quality == VideoQuality::Fhd1080pPremium;

        let mut scored: Vec<(i64, ResolvedVideoStream)> = self
            .streams
            .iter()
            .cloned()
            .map(|s| {
                // Distance from target height (heavily prefer exact match or closest <= target_h)
                let h_score: i64 = if s.height == target_h {
                    10_000
                } else if s.height < target_h {
                    8_000 - ((target_h - s.height) as i64 * 4)
                } else {
                    // Penalize exceeding requested cap unless nothing lower exists
                    4_000 - ((s.height - target_h) as i64 * 6)
                };

                let premium_bonus: i64 = if want_premium {
                    if s.is_premium_bitrate {
                        2_500
                    } else {
                        (s.bitrate / 20_000) as i64
                    }
                } else if s.is_premium_bitrate && quality == VideoQuality::Auto {
                    400
                } else {
                    0
                };

                let hdr_bonus: i64 = if prefer_hdr {
                    if s.is_hdr { 900 } else { 0 }
                } else if s.is_hdr {
                    -600
                } else {
                    200
                };

                let codec_bonus: i64 = match codec_pref {
                    CodecPreference::AutoEfficient => match s.codec {
                        // Prefer VP9 (up to 4K60/8K/HDR10 DXVA) and H.264 (instant MOOV DXVA)
                        // ahead of AV1 in Auto mode because Windows Media Foundation's MP4 source
                        // reader stalls/fails on YouTube's fragmented AV1 DASH streams over IStream.
                        VideoCodec::Vp9 => 360,
                        VideoCodec::H264 => 330,
                        VideoCodec::Av1 => if av1_hw_supported { 180 } else { 120 },
                    },
                    CodecPreference::PreferAv1 => match s.codec {
                        VideoCodec::Av1 => 600,
                        VideoCodec::Vp9 => 300,
                        VideoCodec::H264 => 150,
                    },
                    CodecPreference::PreferVp9 => match s.codec {
                        VideoCodec::Vp9 => 600,
                        VideoCodec::Av1 => 300,
                        VideoCodec::H264 => 200,
                    },
                    CodecPreference::PreferH264 => match s.codec {
                        VideoCodec::H264 => 600,
                        VideoCodec::Vp9 => 250,
                        VideoCodec::Av1 => 150,
                    },
                };

                let fps_bonus = (s.fps as i64).min(60) * 3;
                let br_tie = (s.bitrate / 200_000).min(100) as i64;
                (h_score + premium_bonus + hdr_bonus + codec_bonus + fps_bonus + br_tie, s)
            })
            .collect();

        scored.sort_by_key(|(sc, _)| -*sc);
        scored.into_iter().map(|(_, s)| s).collect()
    }

    /// Return distinct quality options actually available on this video (for the Quality Selector menu).
    pub fn available_qualities(&self) -> Vec<(VideoQuality, String)> {
        let mut out = Vec::new();
        for &q in VideoQuality::ALL_MANUAL {
            let matching = match q {
                VideoQuality::Fhd1080pPremium => self
                    .streams
                    .iter()
                    .find(|s| s.is_premium_bitrate || (s.height == 1080 && s.bitrate >= 3_800_000)),
                other => {
                    let th = other.target_height();
                    self.streams
                        .iter()
                        .find(|s| s.height >= th.saturating_sub(40) && s.height <= th + 60)
                }
            };
            if let Some(s) = matching {
                let mut lbl = q.label().to_string();
                if s.fps >= 50 && !lbl.contains("60") && q != VideoQuality::Fhd1080pPremium {
                    lbl = lbl.replace("p ", "p60 ");
                }
                if s.is_hdr {
                    lbl.push_str(" HDR");
                }
                out.push((q, lbl));
            }
        }
        out
    }

    pub fn has_hdr(&self) -> bool {
        self.streams.iter().any(|s| s.is_hdr)
    }

    pub fn has_av1(&self) -> bool {
        self.streams.iter().any(|s| s.codec == VideoCodec::Av1)
    }
}

#[derive(Debug, Clone)]
pub enum DownloadStatus {
    Queued,
    Downloading { downloaded: u64, total: Option<u64> },
    Completed,
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_youtube_storyboard_spec_and_computes_uv() {
        let spec = "https://i.ytimg.com/sb/dQw4w9WgXcQ/storyboard3_L$L/$N.jpg?sqp=-oaymwENSDfyq4qpAwVwAcABBqLzl_8DBgiI77G7Bg==|48#27#100#10#10#0#default#rs$AOn4CLAbc|80#45#107#10#10#2000#M$M#rs$AOn4CLDef|160#90#107#5#5#2000#M$M#rs$AOn4CLGhi";
        let sb = StoryboardSpec::parse(spec).expect("valid storyboard");
        assert_eq!(sb.levels.len(), 3);
        let (url, uv) = sb.frame_for_secs(52.0, 213.0).expect("frame at 52s");
        // 52s / 2s = frame 26 -> 5x5 sheet 1 (M1), cell 1 -> row 0, col 1
        assert!(url.contains("storyboard3_L2/M1.jpg"), "unexpected url: {url}");
        assert!(url.contains("sigh=rs$AOn4CLGhi"), "missing sigh: {url}");
        assert!((uv[0] - 0.2).abs() < 0.001 && (uv[2] - 0.4).abs() < 0.001);
        assert!((uv[1] - 0.0).abs() < 0.001 && (uv[3] - 0.2).abs() < 0.001);
    }
}
