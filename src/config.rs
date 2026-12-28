use crate::model::{
    AccountInfo, AudioQuality, CodecPreference, DecodeMode, HdrMode, UpscaleMode, VideoItem,
    VideoQuality,
};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum KeybindAction {
    PlayPause,
    NextVideo,
    PrevVideo,
    VolumeUp,
    VolumeDown,
    MuteToggle,
    SeekForward,
    SeekBackward,
    TogglePip,
    TogglePipGhost,
    ShowHideWindow,
}

impl KeybindAction {
    pub const ALL: &'static [KeybindAction] = &[
        KeybindAction::PlayPause,
        KeybindAction::NextVideo,
        KeybindAction::PrevVideo,
        KeybindAction::VolumeUp,
        KeybindAction::VolumeDown,
        KeybindAction::MuteToggle,
        KeybindAction::SeekForward,
        KeybindAction::SeekBackward,
        KeybindAction::TogglePip,
        KeybindAction::TogglePipGhost,
        KeybindAction::ShowHideWindow,
    ];

    pub fn label(self) -> &'static str {
        match self {
            KeybindAction::PlayPause => "Play / Pause",
            KeybindAction::NextVideo => "Next Video",
            KeybindAction::PrevVideo => "Previous Video",
            KeybindAction::VolumeUp => "Volume Up (+5%)",
            KeybindAction::VolumeDown => "Volume Down (-5%)",
            KeybindAction::MuteToggle => "Mute / Unmute",
            KeybindAction::SeekForward => "Seek Forward (+10s)",
            KeybindAction::SeekBackward => "Seek Backward (-10s)",
            KeybindAction::TogglePip => "Toggle Picture-in-Picture",
            KeybindAction::TogglePipGhost => "Toggle PiP Click-Through Ghost Mode",
            KeybindAction::ShowHideWindow => "Show / Hide Window",
        }
    }

    pub fn hotkey_id(self) -> i32 {
        match self {
            KeybindAction::PlayPause => 2001,
            KeybindAction::NextVideo => 2002,
            KeybindAction::PrevVideo => 2003,
            KeybindAction::VolumeUp => 2004,
            KeybindAction::VolumeDown => 2005,
            KeybindAction::MuteToggle => 2006,
            KeybindAction::SeekForward => 2007,
            KeybindAction::SeekBackward => 2008,
            KeybindAction::TogglePip => 2009,
            KeybindAction::TogglePipGhost => 2010,
            KeybindAction::ShowHideWindow => 2011,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
    pub key_name: String,
}

impl KeyCombo {
    pub fn display(&self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        parts.push(self.key_name.clone());
        parts.join(" + ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindEntry {
    pub enabled: bool,
    pub combo: Option<KeyCombo>,
}

/// Persisted Picture-in-Picture preferences (remembers size, corner, opacity, Ghost click-through!).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PipSettings {
    pub width: i32,
    pub height: i32,
    pub pos_x: Option<i32>,
    pub pos_y: Option<i32>,
    pub opacity: f32,
    pub click_through_ghost: bool,
    pub auto_dodge_cursor: bool,
    pub magnetic_snap: bool,
    pub snap_margin_px: i32,
    pub auto_res_by_pip_size: bool,
    pub auto_enter_pip_on_minimize: bool,
}

impl Default for PipSettings {
    fn default() -> Self {
        Self {
            width: 480,
            height: 270,
            pos_x: None,
            pos_y: None,
            opacity: 1.0,
            click_through_ghost: false,
            auto_dodge_cursor: true,
            magnetic_snap: true,
            snap_margin_px: 18,
            auto_res_by_pip_size: true,
            auto_enter_pip_on_minimize: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    // Playback & video quality
    pub volume: f32,
    pub muted: bool,
    pub autoplay_next: bool,
    pub playback_speed: f32,
    pub audio_quality: AudioQuality,
    pub video_quality: VideoQuality,
    pub codec_preference: CodecPreference,
    pub upscale_mode: UpscaleMode,
    pub vsr_strength: u8,
    pub cas_sharpness: f32,
    pub hdr_mode: HdrMode,
    pub normalize_loudness: bool,

    // Hardware & Gaming optimization
    pub decode_mode: DecodeMode,
    pub gaming_auto_optimize: bool,
    pub pin_efficiency_cores: bool,
    pub show_stats_for_nerds: bool,

    // Picture-in-Picture
    pub pip: PipSettings,

    // Offline & storage
    pub offline_mode: bool,
    pub download_dir: PathBuf,
    pub max_thumbnail_cache_mb: usize,

    // Keybinds
    pub global_keybinds_enabled: bool,
    pub keybinds: BTreeMap<KeybindAction, KeybindEntry>,

    // Window & integrations
    pub minimize_to_tray: bool,
    pub theater_mode: bool,
    pub window_width: u32,
    pub window_height: u32,
    pub window_maximized: bool,
    pub discord_rpc_enabled: bool,
    pub discord_rpc_client_id: String,

    // Account & session
    pub account_info: Option<AccountInfo>,
    pub auth_user_index: u8,
    pub recent_searches: Vec<String>,
    pub watch_history: Vec<VideoItem>,
    pub watch_history_paused: bool,
    pub watch_later: Vec<VideoItem>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            volume: 0.85,
            muted: false,
            autoplay_next: true,
            playback_speed: 1.0,
            audio_quality: AudioQuality::High,
            video_quality: VideoQuality::Auto,
            codec_preference: CodecPreference::AutoEfficient,
            upscale_mode: UpscaleMode::Auto,
            vsr_strength: 2,
            cas_sharpness: 0.55,
            hdr_mode: HdrMode::Auto,
            normalize_loudness: true,
            decode_mode: DecodeMode::AutoGamingAware,
            gaming_auto_optimize: true,
            pin_efficiency_cores: true,
            show_stats_for_nerds: false,
            pip: PipSettings::default(),
            offline_mode: false,
            download_dir: default_download_dir(),
            max_thumbnail_cache_mb: 36,
            global_keybinds_enabled: true,
            keybinds: default_keybinds(),
            minimize_to_tray: true,
            theater_mode: false,
            window_width: 1380,
            window_height: 860,
            window_maximized: false,
            discord_rpc_enabled: false,
            discord_rpc_client_id: String::new(),
            account_info: None,
            auth_user_index: 0,
            recent_searches: Vec::new(),
            watch_history: Vec::new(),
            watch_history_paused: false,
            watch_later: Vec::new(),
        }
    }
}

pub fn default_keybinds() -> BTreeMap<KeybindAction, KeybindEntry> {
    let mut map = BTreeMap::new();
    let defaults: &[(KeybindAction, Option<(bool, bool, bool, u32, &str)>)] = &[
        (KeybindAction::PlayPause, Some((false, false, false, 0xB3, "MediaPlayPause"))),
        (KeybindAction::NextVideo, Some((false, false, false, 0xB0, "MediaNextTrack"))),
        (KeybindAction::PrevVideo, Some((false, false, false, 0xB1, "MediaPrevTrack"))),
        (KeybindAction::TogglePip, Some((false, true, false, 0x50, "P"))),       // Alt+P
        (KeybindAction::TogglePipGhost, Some((false, true, false, 0x47, "G"))),  // Alt+G
        (KeybindAction::VolumeUp, None),
        (KeybindAction::VolumeDown, None),
        (KeybindAction::MuteToggle, None),
        (KeybindAction::SeekForward, None),
        (KeybindAction::SeekBackward, None),
        (KeybindAction::ShowHideWindow, None),
    ];
    for &(action, combo_opt) in defaults {
        let combo = combo_opt.map(|(ctrl, alt, shift, vk, name)| KeyCombo {
            ctrl,
            alt,
            shift,
            win: false,
            vk,
            key_name: name.to_string(),
        });
        map.insert(
            action,
            KeybindEntry {
                enabled: combo.is_some(),
                combo,
            },
        );
    }
    map
}

pub fn app_config_dir() -> PathBuf {
    ProjectDirs::from("com", "yt-rust", "yt-rust")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".yt-rust"))
}

pub fn thumb_cache_dir() -> PathBuf {
    app_config_dir().join("thumb_cache")
}

pub fn default_download_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.video_dir().map(|v| v.join("YT-Rust Downloads")))
        .unwrap_or_else(|| app_config_dir().join("downloads"))
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        app_config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut parsed) = serde_json::from_str::<Self>(&raw) {
                for (k, v) in default_keybinds() {
                    parsed.keybinds.entry(k).or_insert(v);
                }
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Create config dir failed: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Serialize settings failed: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("Write settings failed: {e}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredCredentials {
    pub cookie_header: String,
    pub auth_user_index: u8,
}

fn credentials_path() -> PathBuf {
    app_config_dir().join("credentials.dpapi")
}

pub fn save_credentials(creds: &StoredCredentials) -> Result<(), String> {
    let path = credentials_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let plain = serde_json::to_vec(creds).map_err(|e| e.to_string())?;
    let protected = dpapi_protect(&plain)?;
    fs::write(path, protected).map_err(|e| e.to_string())
}

pub fn load_credentials() -> Option<StoredCredentials> {
    let bytes = fs::read(credentials_path()).ok()?;
    let plain = dpapi_unprotect(&bytes).ok()?;
    serde_json::from_slice(&plain).ok()
}

pub fn clear_credentials() {
    let _ = fs::remove_file(credentials_path());
}

#[cfg(windows)]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("CryptProtectData failed".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let res = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as _);
    }
    Ok(res)
}

#[cfg(windows)]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("CryptUnprotectData failed".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let res = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as _);
    }
    Ok(res)
}

#[cfg(not(windows))]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

pub fn open_in_shell(target: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", target])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}
