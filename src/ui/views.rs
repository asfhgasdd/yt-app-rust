#![allow(dead_code)]
use crate::config::{open_in_shell, AppSettings, KeybindAction};
use crate::hardware::{ActiveDecodePlan, HardwareProfile};
use crate::hotkeys::HotkeyRegistrationReport;
use crate::images::ImageCache;
use crate::model::{
    format_duration, AudioQuality, ChannelInfo, ChannelPlaylistCard, ChannelPost, ChannelTabKind,
    CodecPreference, DecodeMode, DownloadStatus, FeedChip, HdrMode, PlaylistPageData, SearchFilter,
    SearchResults, UpscaleMode, VideoItem, VideoQuality, VideoStreamBundle, WatchPageData,
};
use crate::offline::{format_bytes, OfflineManager};
use crate::ui::icons::{icon_button, paint_icon, Icon};
use crate::ui::theme::{
    draw_avatar_circle, draw_thumb, skeleton_color, BG_CHIP, BG_CHIP_HOVER, BG_SURFACE,
    GREEN_ACTIVE, GREEN_OK, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, YT_RED,
};
use crate::video::ActiveVideoStats;
use egui::{
    pos2, vec2, Color32, CornerRadius, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke,
    TextureHandle, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavPage {
    Home,
    Shorts,
    Subscriptions,
    History,
    WatchLater,
    Liked,
    Downloads,
    Trending,
    Gaming,
    Music,
    Search,
    Watch,
    Channel,
    Playlist,
    LiveStudio,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Account,
    HardwareGaming,
    VideoUpscaling,
    Pip,
    Keybinds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerMenuPage {
    #[default]
    Root,
    Quality,
    Upscaling,
    Hdr,
    DecodeMode,
    Codec,
    Speed,
}

pub enum UiIntent {
    OpenVideo(VideoItem),
    OpenChannel(String),
    SelectChannelTab {
        channel_id: String,
        kind: ChannelTabKind,
        params: Option<String>,
    },
    SearchInChannel {
        channel_id: String,
        query: String,
    },
    SelectChannelSortChip {
        channel_id: String,
        label: String,
        token: Option<String>,
    },
    OpenPlaylist(String),
    PlayPlaylist {
        videos: Vec<VideoItem>,
        start_index: usize,
    },
    JumpPlaylistQueue(usize),
    ClearPlaylistQueue,
    LoadShortsFeed,
    GoToPage(NavPage),
    SelectHomeChip(Option<FeedChip>),
    SelectRelatedChip(String),
    LoadMoreHome,
    LoadMoreSearch,
    RunSearch { query: String, filter: SearchFilter },
    TogglePlayPause,
    ToggleAutoplay,
    ToggleCommentSort,
    StopPlayback,
    PlayNext,
    PlayPrev,
    SeekTo(f64),
    SetVolume(f32),
    ToggleMute,
    ToggleTheater,
    ToggleFullscreen,
    TogglePip,
    TogglePipGhost,
    SetPipPreset(i32, i32),
    SetVideoQuality(VideoQuality),
    SetUpscaleMode(UpscaleMode),
    SetHdrMode(HdrMode),
    SetDecodeMode(DecodeMode),
    SetCodecPref(CodecPreference),
    SetPlaybackSpeed(f32),
    SetHold2xSpeed(bool),
    ToggleStatsForNerds,
    ToggleLike(VideoItem),
    ToggleDislike(VideoItem),
    ToggleSubscribe { channel_id: String, subscribe: bool },
    ToggleWatchLater(VideoItem),
    RemoveFromHistory(String),
    ClearWatchHistory,
    ToggleWatchHistoryPaused,
    DownloadVideo(VideoItem),
    DeleteDownload(String),
    CopyText { text: String, toast: String },
    OpenShareModal(VideoItem),
    StartGoogleSignIn,
    CancelGoogleSignIn,
    SignOut,
    StartRecordingKeybind(KeybindAction),
    CancelRecordingKeybind,
    ClearKeybind(KeybindAction),
    ResetDefaultKeybinds,
    ApplyDownloadDir(String),
    SettingsChanged,
    HotkeysChanged,
    PipSettingsChanged,
    HardwarePlanChanged,
    ShortsStep(i32),
    PrefetchVideo(String),
    PostComment(String),
    PostCommentReply { comment_idx: usize, text: String },
    ToggleCommentLike { comment_idx: usize, is_like: bool },
    ToggleCommentReplies(usize),
    SendWatchLiveChat(String),
    SendStudioLiveChat(String),
    OpenUploadModal,
    PickUploadVideoFile,
    PickUploadThumbnailFile,
    StartVideoUpload,
    RefreshLiveStudio,
    OpenExternalUrl(String),
}

pub struct ViewCtx<'a> {
    pub settings: &'a mut AppSettings,
    pub hw: &'a HardwareProfile,
    pub active_plan: &'a ActiveDecodePlan,
    pub is_gaming: bool,
    pub offline: &'a OfflineManager,
    pub images: &'a mut ImageCache,
    pub hotkey_report: &'a HotkeyRegistrationReport,
    pub recording_keybind: Option<KeybindAction>,

    // Playback state
    pub current_video: Option<&'a VideoItem>,
    pub is_playing: bool,
    pub pos_secs: f64,
    pub dur_secs: f64,
    pub video_loading: bool,
    pub video_buffered_frac: f32,
    pub video_texture: Option<&'a TextureHandle>,
    pub video_stats: Option<&'a ActiveVideoStats>,
    pub video_bundle: Option<&'a VideoStreamBundle>,
    pub pip_open: bool,
    pub pip_ghost: bool,
    pub active_playlist_queue: &'a [VideoItem],
    pub active_playlist_index: usize,
    pub player_osd: Option<&'a (String, f32)>,

    // Player settings menu state
    pub player_menu_open: &'a mut bool,
    pub player_menu_page: &'a mut PlayerMenuPage,
    pub watch_desc_expanded: &'a mut bool,

    // Page data
    pub home_loading: bool,
    pub home_loading_more: bool,
    pub home_chips: &'a [FeedChip],
    pub home_videos: &'a [VideoItem],
    pub home_shorts: &'a [VideoItem],
    pub home_shorts_offset: &'a mut usize,
    pub home_has_more: bool,
    pub selected_home_chip: Option<&'a str>,

    pub feed_loading: bool,
    pub feed_videos: &'a [VideoItem],

    pub shorts_loading: bool,
    pub shorts_index: usize,
    pub shorts_comments_open: &'a mut bool,
    pub shorts_slide_progress: f32,
    pub shorts_slide_dir: i32,
    pub shorts_prev_thumb_url: Option<&'a str>,
    pub shorts_scroll_accum: &'a mut f32,

    pub search_query: &'a str,
    pub search_filter: &'a mut SearchFilter,
    pub search_loading: bool,
    pub search_loading_more: bool,
    pub search_results: Option<&'a SearchResults>,

    // Watch / Comments / Live Chat state
    pub watch_loading: bool,
    pub watch_data: Option<&'a WatchPageData>,
    pub selected_related_chip: Option<&'a str>,
    pub comment_sort_newest: bool,
    pub comment_draft: &'a mut String,
    pub comment_focused: &'a mut bool,
    pub reply_target_idx: &'a mut Option<usize>,
    pub reply_draft: &'a mut String,
    pub watch_live_chat: &'a [crate::model::LiveChatMessage],
    pub watch_live_chat_draft: &'a mut String,

    pub channel_loading: bool,
    pub channel_info: Option<&'a ChannelInfo>,
    pub channel_search_open: &'a mut bool,
    pub channel_search_query: &'a mut String,
    pub channel_about_open: &'a mut bool,

    pub playlist_loading: bool,
    pub playlist_data: Option<&'a PlaylistPageData>,

    pub settings_tab: &'a mut SettingsTab,
    pub download_dir_draft: &'a mut String,
    pub auth_busy: bool,
    pub auth_status: Option<&'a (bool, String)>,
}

/// Paints YouTube's authentic centered white indeterminate spinning circle (`.ytp-spinner`)
/// with a soft multi-layer drop shadow so it remains crisp over bright video frames.
fn paint_youtube_spinner(p: &egui::Painter, center: egui::Pos2, radius: f32, time_secs: f64) {
    let t = time_secs as f32;
    let base_angle = t * std::f32::consts::TAU * 0.78;
    // Breathing Material/YouTube arc sweep between ~55 deg and ~260 deg
    let sweep = 0.95 + 3.55 * (0.5 + 0.5 * (t * 2.6).sin());
    let segs = 32usize;
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let a = base_angle + sweep * (i as f32 / segs as f32);
        pts.push(pos2(center.x + radius * a.cos(), center.y + radius * a.sin()));
    }
    // Subtle soft drop shadow (keeps spinner legible on bright frames without a harsh outline)
    let shadow_layers: &[(f32, f32, u8)] = &[
        (9.5, 1.2, 14),
        (6.5, 1.0, 24),
    ];
    for &(sw, dy, alpha) in shadow_layers {
        let spts: Vec<egui::Pos2> = pts.iter().map(|pt| pos2(pt.x, pt.y + dy)).collect();
        p.add(egui::Shape::line(
            spts,
            Stroke::new(sw, Color32::from_rgba_unmultiplied(0, 0, 0, alpha)),
        ));
    }
    p.add(egui::Shape::line(
        pts,
        Stroke::new(4.2_f32, Color32::from_rgba_unmultiplied(238, 238, 238, 235)),
    ));
}

/// Paints YouTube's signature played progress bar with smooth Red (`#FF0033`) -> Pink/Magenta (`#FF1A75`)
/// color transition approaching the scrubber head!
fn paint_yt_played_gradient_bar(
    p: &egui::Painter,
    x0: f32,
    x1: f32,
    bar_left: f32,
    bar_fx: f32,
    ty: f32,
    bar_h: f32,
    radius: u8,
) {
    if x1 <= x0 + 0.2 {
        return;
    }
    let total_played = (bar_fx - bar_left).max(1.0);
    let steps = 32usize;
    let seg_w = (x1 - x0) / steps as f32;
    for i in 0..steps {
        let sx0 = x0 + i as f32 * seg_w;
        let sx1 = if i + 1 == steps { x1 } else { sx0 + seg_w + 0.4 };
        let mid_u = (((sx0 + sx1) * 0.5 - bar_left) / total_played).clamp(0.0, 1.0);
        // Smooth transition from #FF0033 -> #FF1A75 over the final 35% of the played bar
        let g_t = ((mid_u - 0.65) / 0.35).clamp(0.0, 1.0);
        let r = 255u8;
        let g = (g_t * 28.0).round() as u8;
        let b = (51.0 + g_t * 72.0).round() as u8;
        let cr = if i == 0 {
            CornerRadius { nw: radius, sw: radius, ne: 0, se: 0 }
        } else if i + 1 == steps {
            CornerRadius { nw: 0, sw: 0, ne: radius, se: radius }
        } else {
            CornerRadius::ZERO
        };
        p.rect_filled(
            Rect::from_min_max(pos2(sx0, ty - bar_h * 0.5), pos2(sx1, ty + bar_h * 0.5)),
            cr,
            Color32::from_rgb(r, g, b),
        );
    }
}

/// Paints a smooth multi-band vertical gradient scrim (zero harsh horizontal edge!).
fn paint_vertical_gradient_scrim(
    p: &egui::Painter,
    rect: Rect,
    top_alpha: u8,
    bottom_alpha: u8,
    corner_radius: CornerRadius,
) {
    let steps = 12usize;
    let h = rect.height() / steps as f32;
    for i in 0..steps {
        let t = (i as f32 + 0.5) / steps as f32;
        // Smooth quadratic ease for natural YouTube vignette falloff
        let eased = if bottom_alpha >= top_alpha {
            t * t
        } else {
            1.0 - (1.0 - t) * (1.0 - t)
        };
        let a = (top_alpha as f32 + (bottom_alpha as f32 - top_alpha as f32) * eased).round() as u8;
        if a == 0 {
            continue;
        }
        let r = Rect::from_min_max(
            pos2(rect.left(), rect.top() + i as f32 * h),
            pos2(rect.right(), (rect.top() + (i + 1) as f32 * h).min(rect.bottom())),
        );
        let cr = if i == 0 {
            CornerRadius { nw: corner_radius.nw, ne: corner_radius.ne, sw: 0, se: 0 }
        } else if i + 1 == steps {
            CornerRadius { nw: 0, ne: 0, sw: corner_radius.sw, se: corner_radius.se }
        } else {
            CornerRadius::ZERO
        };
        p.rect_filled(r, cr, Color32::from_rgba_unmultiplied(0, 0, 0, a));
    }
}

/// Clamp a title cleanly to ~2 desktop lines with an ellipsis so every Home/Feed row aligns evenly.
fn clamp_two_lines(title: &str, max_chars: usize) -> String {
    let clean = title.replace('\n', " ");
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= max_chars {
        return clean;
    }
    let cut = max_chars.saturating_sub(1);
    let mut s: String = chars[..cut].iter().collect();
    if let Some(sp) = s.rfind(' ') {
        if sp > cut / 2 {
            s.truncate(sp);
        }
    }
    format!("{}…", s.trim_end())
}

/// Authentic YouTube 16:9 Home/Feed video card (rounded 12px thumbnail, duration badge,
/// circular 36px channel avatar, 2-line clamped title, channel name, views · date, 3-dot quick menu).
pub fn render_video_card(
    ui: &mut Ui,
    item: &VideoItem,
    card_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let thumb_h = (card_w * 9.0 / 16.0).round();
    ui.allocate_ui_with_layout(
        vec2(card_w, thumb_h + 112.0),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let tex = images.get_or_load_wide(
                item.local_thumb_path.as_deref(),
                item.thumbnail_url.as_deref(),
            );
            let thumb_resp = draw_thumb(ui, tex.as_ref(), vec2(card_w, thumb_h), 12);
            let r = thumb_resp.rect;
            let p = ui.painter();

            if thumb_resp.hovered() {
                p.rect_filled(
                    r,
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                );
            }

            // Duration or LIVE badge bottom-right (exact youtube.com: never cover top-left art!)
            let dur = item.duration_display();
            if !dur.is_empty() {
                let badge_w = (dur.len() as f32 * 7.0 + 12.0).max(34.0);
                let br = Rect::from_min_max(
                    pos2(r.right() - badge_w - 8.0, r.bottom() - 24.0),
                    pos2(r.right() - 8.0, r.bottom() - 6.0),
                );
                let fill = if item.is_live {
                    YT_RED
                } else {
                    Color32::from_rgba_unmultiplied(0, 0, 0, 210)
                };
                p.rect_filled(br, CornerRadius::same(4), fill);
                p.text(
                    br.center(),
                    egui::Align2::CENTER_CENTER,
                    &dur,
                    egui::FontId::proportional(11.5),
                    Color32::WHITE,
                );
            }

            if thumb_resp.hovered() {
                intents.push(UiIntent::PrefetchVideo(item.video_id.clone()));
            }
            if thumb_resp.clicked() {
                intents.push(UiIntent::OpenVideo(item.clone()));
            }

            ui.add_space(12.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let av = images.get_or_load_row(None, item.channel_avatar_url.as_deref());
                let av_resp = draw_avatar_circle(ui, av.as_ref(), 36.0, &item.channel_name);
                if av_resp.clicked() {
                    if let Some(ref cid) = item.channel_id {
                        intents.push(UiIntent::OpenChannel(cid.clone()));
                    }
                }

                let text_w = (card_w - 48.0 - 26.0).max(110.0);
                let approx_two_line_chars = ((text_w / 7.1) * 1.9).clamp(38.0, 76.0) as usize;
                let clamped_title = clamp_two_lines(&item.title, approx_two_line_chars);

                ui.allocate_ui_with_layout(
                    vec2(text_w, 94.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_min_width(text_w);
                        ui.set_max_width(text_w);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let title_resp = ui.add(
                            egui::Label::new(
                                RichText::new(&clamped_title)
                                    .size(14.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            )
                            .wrap()
                            .sense(Sense::click()),
                        );
                        if title_resp.clicked() {
                            intents.push(UiIntent::OpenVideo(item.clone()));
                        }

                        let ch_resp = ui.add(
                            egui::Label::new(
                                RichText::new(&item.channel_name)
                                    .size(12.5)
                                    .color(TEXT_SECONDARY),
                            )
                            .truncate()
                            .sense(Sense::click()),
                        );
                        if ch_resp.clicked() {
                            if let Some(ref cid) = item.channel_id {
                                intents.push(UiIntent::OpenChannel(cid.clone()));
                            }
                        }

                        let meta = item.meta_line();
                        if !meta.is_empty() {
                            ui.add(
                                egui::Label::new(RichText::new(meta).size(12.0).color(TEXT_SECONDARY))
                                    .truncate(),
                            );
                        }
                    },
                );

                // Subtle 3-dot More actions menu button (custom dark YouTube menu, zero ugly default buttons!)
                let menu_btn = icon_button(
                    ui,
                    Icon::MoreVert,
                    15.0,
                    24.0,
                    TEXT_SECONDARY,
                    Color32::WHITE,
                    "More actions",
                );
                let popup_id = menu_btn.id.with("card_menu");
                if menu_btn.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(popup_id));
                }
                egui::popup_below_widget(
                    ui,
                    popup_id,
                    &menu_btn,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        Frame::new()
                            .fill(Color32::from_rgb(40, 40, 40))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(0, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(196.0);
                                if yt_popup_menu_row(ui, Icon::WatchLater, "Save to Watch later") {
                                    intents.push(UiIntent::ToggleWatchLater(item.clone()));
                                }
                                if yt_popup_menu_row(ui, Icon::Downloads, "Download") {
                                    intents.push(UiIntent::DownloadVideo(item.clone()));
                                }
                                if let Some(ref cid) = item.channel_id {
                                    if yt_popup_menu_row(ui, Icon::Account, "Go to channel") {
                                        intents.push(UiIntent::OpenChannel(cid.clone()));
                                    }
                                }
                                if yt_popup_menu_row(ui, Icon::Share, "Share") {
                                    intents.push(UiIntent::OpenShareModal(item.clone()));
                                }
                            });
                    },
                );
            });
        },
    );
}

/// Authentic YouTube dark popup menu item row (left icon + left-aligned label, full-width hover highlight).
pub fn yt_popup_menu_row(ui: &mut Ui, icon: Icon, label: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(180.0), 36.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(62, 62, 62));
    }
    paint_icon(ui.painter(), pos2(r.left() + 22.0, r.center().y), 16.0, icon, TEXT_PRIMARY);
    ui.painter().text(
        pos2(r.left() + 44.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.5),
        TEXT_PRIMARY,
    );
    resp.clicked()
}

fn render_home_shorts_shelf(
    ui: &mut Ui,
    avail_w: f32,
    shorts: &[VideoItem],
    offset: &mut usize,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let visible = ((avail_w / 215.0).floor() as usize).clamp(3, 5);
    let max_off = shorts.len().saturating_sub(visible);
    if *offset > max_off {
        *offset = max_off;
    }

    ui.add_space(6.0);
    ui.allocate_ui_with_layout(
        vec2(avail_w, 38.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(avail_w);
            let (ir, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            paint_icon(ui.painter(), ir.center(), 20.0, Icon::ShortsFilled, YT_RED);
            ui.add_space(4.0);
            ui.label(RichText::new("Shorts").size(20.0).strong().color(TEXT_PRIMARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_next = *offset < max_off;
                if circular_chevron_btn(ui, Icon::ChevronRight, can_next, "Next Shorts").clicked()
                    && can_next
                {
                    *offset = (*offset + visible).min(max_off);
                }
                ui.add_space(6.0);
                let can_prev = *offset > 0;
                if circular_chevron_btn(ui, Icon::ChevronLeft, can_prev, "Previous Shorts").clicked()
                    && can_prev
                {
                    *offset = offset.saturating_sub(visible);
                }
            });
        },
    );
    ui.add_space(12.0);

    // Exact youtube.com Home Shorts shelf: 5 cards fitting exact grid width at 2:3 ratio (NO scrollbar!)
    let gap = 16.0_f32;
    let card_w = ((avail_w - gap * (visible.saturating_sub(1) as f32)) / visible as f32).max(160.0);
    let card_h = (card_w * 1.50).round().clamp(240.0, 345.0);
    let slice_end = (*offset + visible).min(shorts.len());

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for s in &shorts[*offset..slice_end] {
            ui.allocate_ui_with_layout(
                vec2(card_w, card_h + 70.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    let tex = images.get_or_load_portrait(None, s.thumbnail_url.as_deref());
                    if draw_thumb(ui, tex.as_ref(), vec2(card_w, card_h), 12).clicked() {
                        let mut short_item = s.clone();
                        short_item.is_short = true;
                        intents.push(UiIntent::OpenVideo(short_item));
                    }
                    ui.add_space(8.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let title_w = (card_w - 26.0).max(100.0);
                        ui.allocate_ui(vec2(title_w, 40.0), |ui| {
                            ui.set_max_width(title_w);
                            let t = clamp_two_lines(&s.title, 42);
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(t).size(13.5).strong().color(TEXT_PRIMARY),
                                    )
                                    .wrap()
                                    .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                let mut short_item = s.clone();
                                short_item.is_short = true;
                                intents.push(UiIntent::OpenVideo(short_item));
                            }
                        });
                        let mb = icon_button(
                            ui,
                            Icon::MoreVert,
                            14.0,
                            22.0,
                            TEXT_SECONDARY,
                            Color32::WHITE,
                            "More actions",
                        );
                        let pid = mb.id.with("sh_card_menu");
                        if mb.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(pid));
                        }
                        egui::popup_below_widget(
                            ui,
                            pid,
                            &mb,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                Frame::new()
                                    .fill(Color32::from_rgb(40, 40, 40))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(0, 6))
                                    .show(ui, |ui| {
                                        ui.set_min_width(180.0);
                                        if yt_popup_menu_row(ui, Icon::WatchLater, "Save to Watch later") {
                                            intents.push(UiIntent::ToggleWatchLater(s.clone()));
                                        }
                                        if yt_popup_menu_row(ui, Icon::Share, "Share") {
                                            intents.push(UiIntent::OpenShareModal(s.clone()));
                                        }
                                    });
                            },
                        );
                    });
                    if let Some(ref vw) = s.view_count_text {
                        ui.label(RichText::new(vw).size(12.0).color(TEXT_SECONDARY));
                    }
                },
            );
        }
    });
    ui.add_space(22.0);
}

fn circular_chevron_btn(ui: &mut Ui, icon: Icon, enabled: bool, tooltip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let bg = if !enabled {
        Color32::from_rgb(24, 24, 24)
    } else if resp.hovered() {
        BG_CHIP_HOVER
    } else {
        BG_CHIP
    };
    ui.painter().circle_filled(r.center(), 16.0, bg);
    paint_icon(
        ui.painter(),
        r.center(),
        14.0,
        icon,
        if enabled { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    if !tooltip.is_empty() && enabled {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

pub fn render_home(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    // 1. Horizontal Category Filter Chips bar (exact youtube.com 32px chips + crisp spacing!)
    if !v.home_chips.is_empty() {
        ScrollArea::horizontal()
            .id_salt("yt_home_chips")
            .drag_to_scroll(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for chip in v.home_chips {
                        let sel = v
                            .selected_home_chip
                            .map(|s| s == chip.label)
                            .unwrap_or(chip.is_selected);
                        let btn = egui::Button::new(
                            RichText::new(&chip.label)
                                .size(13.5)
                                .strong()
                                .color(if sel { Color32::from_rgb(15, 15, 15) } else { TEXT_PRIMARY }),
                        )
                        .fill(if sel { TEXT_PRIMARY } else { BG_CHIP })
                        .corner_radius(CornerRadius::same(8))
                        .min_size(vec2(0.0, 32.0));
                        if ui.add(btn).clicked() {
                            if chip.label == "All" {
                                intents.push(UiIntent::SelectHomeChip(None));
                            } else {
                                intents.push(UiIntent::SelectHomeChip(Some(chip.clone())));
                            }
                        }
                    }
                });
            });
        ui.add_space(18.0);
    }

    let scroll_out = ScrollArea::vertical()
        .id_salt("yt_home_grid_scroll")
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if v.home_loading && v.home_videos.is_empty() {
                render_skeleton_grid(ui);
                return;
            }

            // Subtract 14px for scrollbar gutter so rightmost column & 3-dot menus NEVER clip!
            // 355px divisor gives YouTube's authentic 3-column desktop grid at 1440px and 4 columns at 1920px!
            let avail = (ui.available_width() - 14.0).max(320.0);
            let cols = ((avail / 355.0).floor() as usize).clamp(1, 4);
            let gap = 16.0_f32;
            let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(240.0);

            // Authentic youtube.com Home layout: first 2 rows of 16:9 videos, then Shorts shelf, then endless grid!
            let split_at = (cols * 2).min(v.home_videos.len());
            let (top_videos, rest_videos) = v.home_videos.split_at(split_at);
            let card_h = (card_w * 9.0 / 16.0).round() + 112.0;
            let clip = ui.clip_rect();

            for chunk in top_videos.chunks(cols) {
                let row_top = ui.cursor().top();
                if row_top + card_h < clip.top() - 140.0 || row_top > clip.bottom() + 140.0 {
                    ui.allocate_space(vec2(avail, card_h));
                } else {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for item in chunk {
                            render_video_card(ui, item, card_w, v.images, intents);
                        }
                    });
                }
                ui.add_space(22.0);
            }

            if !v.home_shorts.is_empty() && v.selected_home_chip.is_none() {
                render_home_shorts_shelf(
                    ui,
                    avail,
                    v.home_shorts,
                    v.home_shorts_offset,
                    v.images,
                    intents,
                );
            }

            for chunk in rest_videos.chunks(cols) {
                let row_top = ui.cursor().top();
                if row_top + card_h < clip.top() - 140.0 || row_top > clip.bottom() + 140.0 {
                    ui.allocate_space(vec2(avail, card_h));
                } else {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for item in chunk {
                            render_video_card(ui, item, card_w, v.images, intents);
                        }
                    });
                }
                ui.add_space(22.0);
            }

            // Sleek inline bottom skeleton row while infinite scroll loads the next batch!
            if v.home_loading_more {
                render_skeleton_row(ui, cols, card_w, gap);
                ui.add_space(16.0);
            } else if v.home_has_more {
                ui.add_space(8.0);
            }
        });

    // TRUE INFINITE SCROLL: seamlessly loads next batch whenever within 520px of bottom!
    let content_h = scroll_out.content_size.y;
    let view_h = scroll_out.inner_rect.height();
    let offset_y = scroll_out.state.offset.y;
    if v.home_has_more
        && !v.home_loading
        && !v.home_loading_more
        && !v.home_videos.is_empty()
        && offset_y + view_h >= (content_h - 520.0).max(0.0)
    {
        intents.push(UiIntent::LoadMoreHome);
    }
}

/// Exact desktop `youtube.com/watch?v=...` Watch Page with Player, Settings Gear (Quality +
/// Video Upscaling + HDR + Decode Mode + Codec + Speed + Stats for Nerds), PiP, Theater,
/// Fullscreen, Channel + Subscribe, Like/Dislike/Share/Download, Description + Chapters,
/// Comments, and Up Next recommended videos!
fn handle_hold_2x_and_click(
    ui: &Ui,
    vrect: Rect,
    vresp: &egui::Response,
    allow_canvas_gesture: bool,
    allow_double_click_fs: bool,
    intents: &mut Vec<UiIntent>,
) {
    let start_id = egui::Id::new("yt_hold2x_start");
    let active_id = egui::Id::new("yt_hold2x_active");
    let suppress_id = egui::Id::new("yt_hold2x_suppress");
    let now = ui.ctx().input(|i| i.time);
    let primary_down = ui.ctx().input(|i| i.pointer.primary_down());

    let mut press_start: Option<f64> = ui.ctx().data(|d| d.get_temp(start_id)).unwrap_or(None);
    let mut active_2x: bool = ui.ctx().data(|d| d.get_temp(active_id)).unwrap_or(false);
    let mut suppress_click: bool = ui.ctx().data(|d| d.get_temp(suppress_id)).unwrap_or(false);

    if allow_canvas_gesture && vresp.is_pointer_button_down_on() && primary_down {
        let t0 = *press_start.get_or_insert(now);
        if now - t0 >= 0.25 {
            if !active_2x {
                active_2x = true;
                suppress_click = true;
                intents.push(UiIntent::SetHold2xSpeed(true));
            }
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
    } else if !primary_down {
        press_start = None;
        if active_2x {
            active_2x = false;
            intents.push(UiIntent::SetHold2xSpeed(false));
        }
    }

    if active_2x {
        // Authentic desktop youtube.com top-center "2x  ▶▶" speed boost pill!
        let p = ui.painter();
        let pill = Rect::from_center_size(pos2(vrect.center().x, vrect.top() + 30.0), vec2(84.0, 32.0));
        p.rect_filled(pill, CornerRadius::same(16), Color32::from_rgba_unmultiplied(12, 12, 12, 195));
        p.text(
            pill.center(),
            egui::Align2::CENTER_CENTER,
            "2x  ▶▶",
            egui::FontId::proportional(13.5),
            Color32::WHITE,
        );
        ui.ctx().request_repaint();
    }

    if allow_double_click_fs && vresp.double_clicked() && allow_canvas_gesture {
        suppress_click = false;
        intents.push(UiIntent::ToggleFullscreen);
    } else if vresp.clicked() && allow_canvas_gesture {
        if suppress_click {
            suppress_click = false;
        } else {
            intents.push(UiIntent::TogglePlayPause);
        }
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(start_id, press_start);
        d.insert_temp(active_id, active_2x);
        d.insert_temp(suppress_id, suppress_click);
    });
}

fn clamp_single_line(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

pub fn render_watch(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    let total_w = (ui.available_width() - 14.0).max(640.0);
    let theater = v.settings.theater_mode || total_w < 1020.0;

    let watch_scroll_id = v
        .current_video
        .map(|c| c.video_id.as_str())
        .unwrap_or("none");
    ScrollArea::vertical()
        .id_salt(("yt_watch_scroll", watch_scroll_id))
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if theater {
                // Theater mode: full-width 16:9 player on top, then 2-column metadata + Up Next below
                let pw = total_w.min(1600.0);
                let ph = (pw * 9.0 / 16.0).clamp(320.0, 720.0);
                render_video_player_box(ui, vec2(pw, ph), false, v, intents);
                ui.add_space(14.0);
                let right_w = 380.0_f32.min(total_w * 0.34);
                let left_w = (total_w - right_w - 24.0).max(320.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 10.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| render_watch_metadata_and_comments(ui, left_w, v, intents),
                    );
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(
                        vec2(right_w, 10.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| render_watch_up_next(ui, right_w, v, intents),
                    );
                });
            } else {
                // Classic desktop 2-column Watch layout (~70% primary / ~30% Up Next)
                let right_w = (total_w * 0.29).clamp(340.0, 412.0);
                let left_w = (total_w - right_w - 24.0).max(520.0);
                let ph = (left_w * 9.0 / 16.0).round();

                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 10.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            render_video_player_box(ui, vec2(left_w, ph), false, v, intents);
                            ui.add_space(12.0);
                            render_watch_metadata_and_comments(ui, left_w, v, intents);
                        },
                    );
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(
                        vec2(right_w, 10.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| render_watch_up_next(ui, right_w, v, intents),
                    );
                });
            }
            ui.add_space(32.0);
        });
}

/// Shared YouTube 16:9 interactive player box used in Watch Page AND Fullscreen!
pub fn render_video_player_box(
    ui: &mut Ui,
    size: Vec2,
    is_fullscreen: bool,
    v: &mut ViewCtx<'_>,
    intents: &mut Vec<UiIntent>,
) {
    let radius = if is_fullscreen { 0 } else { 12 };
    let (vrect, vresp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(vrect, CornerRadius::same(radius), Color32::BLACK);

    // 1. Video frame or high-res poster
    if v.pip_open && !is_fullscreen {
        // Show clean "Playing in Picture-in-Picture" notice in the main tab
        p.rect_filled(vrect, CornerRadius::same(radius), Color32::from_rgb(18, 18, 18));
        p.text(
            pos2(vrect.center().x, vrect.center().y - 12.0),
            egui::Align2::CENTER_CENTER,
            "Playing in Picture-in-Picture",
            egui::FontId::proportional(17.0),
            Color32::WHITE,
        );
        p.text(
            pos2(vrect.center().x, vrect.center().y + 14.0),
            egui::Align2::CENTER_CENTER,
            "Click here or press Alt+P to return video to main window",
            egui::FontId::proportional(13.0),
            TEXT_SECONDARY,
        );
        if vresp.clicked() {
            intents.push(UiIntent::TogglePip);
        }
        return;
    }

    // Aspect-locked video rect inside `vrect`
    let aspect = v
        .video_stats
        .filter(|s| s.src_width > 0 && s.src_height > 0)
        .map(|s| s.src_width as f32 / s.src_height as f32)
        .unwrap_or(16.0 / 9.0);
    let draw_r = if vrect.width() / vrect.height().max(1.0) > aspect {
        let h = vrect.height();
        Rect::from_center_size(vrect.center(), vec2(h * aspect, h))
    } else {
        let w = vrect.width();
        Rect::from_center_size(vrect.center(), vec2(w, w / aspect))
    };

    if let Some(tex) = v.video_texture {
        egui::Image::new((tex.id(), draw_r.size()))
            .corner_radius(CornerRadius::same(radius))
            .paint_at(ui, draw_r);
    } else if let Some(vid) = v.current_video {
        if let Some(poster) = v
            .images
            .get_or_load_wide(vid.local_thumb_path.as_deref(), vid.thumbnail_url.as_deref())
        {
            egui::Image::new((poster.id(), draw_r.size()))
                .corner_radius(CornerRadius::same(radius))
                .paint_at(ui, draw_r);
        }
    }

    if v.video_loading {
        let t = ui.ctx().input(|i| i.time);
        paint_youtube_spinner(p, vrect.center(), 24.0, t);
        ui.ctx().request_repaint();
    }

    // Hold-click on video canvas for 2x speed (exact youtube.com behavior: >=250ms hold -> 2x pill, release -> restore speed without pausing!)
    let hud_zone = Rect::from_min_max(pos2(vrect.left(), vrect.bottom() - 68.0), vrect.max);
    let pointer_in_hud = ui
        .ctx()
        .input(|i| i.pointer.hover_pos().map(|pt| hud_zone.contains(pt)).unwrap_or(false));
    handle_hold_2x_and_click(
        ui,
        vrect,
        &vresp,
        !pointer_in_hud && !*v.player_menu_open,
        true,
        intents,
    );

    // 1b. Translucent Center OSD Feedback Pill (keyboard Play/Pause, +10s/-5s, Volume %, Speed 1.25x!)
    if let Some((osd_text, alpha)) = v.player_osd {
        let a = (*alpha).clamp(0.0, 1.0);
        if a > 0.02 {
            let bg_a = (185.0 * a).round() as u8;
            let fg_a = (255.0 * a).round() as u8;
            let ow = (osd_text.len() as f32 * 9.5 + 34.0).clamp(76.0, 200.0);
            let or = Rect::from_center_size(pos2(vrect.center().x, vrect.center().y - 12.0), vec2(ow, 44.0));
            p.rect_filled(or, CornerRadius::same(22), Color32::from_rgba_unmultiplied(12, 12, 12, bg_a));
            p.text(
                or.center(),
                egui::Align2::CENTER_CENTER,
                osd_text,
                egui::FontId::proportional(16.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, fg_a),
            );
            ui.ctx().request_repaint();
        }
    }

    // 2a. Clean live VSR / Upscaler / RTX HDR top-right pill (shown on hover, paused, or Stats for Nerds; hidden while Settings popup is open!)
    let pointer_over_player = ui
        .ctx()
        .input(|i| i.pointer.hover_pos().map(|pt| vrect.contains(pt)).unwrap_or(false));
    if !*v.player_menu_open && (pointer_over_player || !v.is_playing || v.settings.show_stats_for_nerds) {
        if let Some(st) = v.video_stats {
            let is_upscaling_now = st.out_height > st.src_height && st.src_height > 0;
            let has_active_up = st.vsr_hardware_active
                || (st.upscale_label != "Off" && v.settings.upscale_mode.is_enabled());
            if has_active_up || st.rtx_hdr_active {
                let live_txt = if st.vsr_hardware_active && is_upscaling_now {
                    format!("{} · {}p→{}p", st.upscale_label, st.src_height, st.out_height)
                } else if st.vsr_hardware_active {
                    format!("{} Active", st.upscale_label)
                } else if is_upscaling_now && st.upscale_label != "Off" {
                    format!("{} · {}p→{}p", st.upscale_label, st.src_height, st.out_height)
                } else if st.upscale_label != "Off" {
                    format!("{} Active", st.upscale_label)
                } else {
                    String::new()
                };
                let full_pill = match (live_txt.is_empty(), st.rtx_hdr_active) {
                    (false, true) => format!("{live_txt} · RTX HDR"),
                    (false, false) => live_txt,
                    (true, true) => "RTX HDR Active".to_string(),
                    (true, false) => String::new(),
                };
                if !full_pill.is_empty() && vrect.width() >= 340.0 {
                    let pw = (full_pill.len() as f32 * 6.4 + 26.0).min(vrect.width() - 28.0);
                    let pr = Rect::from_min_size(
                        pos2(vrect.right() - pw - 12.0, vrect.top() + 12.0),
                        vec2(pw, 24.0),
                    );
                    let fill = if st.vsr_hardware_active {
                        Color32::from_rgba_unmultiplied(14, 52, 30, 210)
                    } else {
                        Color32::from_rgba_unmultiplied(18, 36, 56, 205)
                    };
                    let stroke_col = if st.vsr_hardware_active {
                        Color32::from_rgb(52, 211, 120)
                    } else {
                        Color32::from_rgb(80, 175, 255)
                    };
                    p.rect_filled(pr, CornerRadius::same(12), fill);
                    p.rect_stroke(pr, CornerRadius::same(12), Stroke::new(1.0_f32, stroke_col), egui::StrokeKind::Inside);
                    p.circle_filled(pos2(pr.left() + 10.0, pr.center().y), 3.5, stroke_col);
                    p.text(
                        pos2(pr.left() + 18.0, pr.center().y),
                        egui::Align2::LEFT_CENTER,
                        &full_pill,
                        egui::FontId::proportional(11.0),
                        Color32::WHITE,
                    );
                }
            }
        }
    }

    // 2b. Stats for Nerds overlay (top-left of video when enabled)
    if v.settings.show_stats_for_nerds {
        let stats_r = Rect::from_min_size(pos2(vrect.left() + 14.0, vrect.top() + 14.0), vec2(360.0, 146.0));
        p.rect_filled(stats_r, CornerRadius::same(8), Color32::from_rgba_unmultiplied(12, 12, 12, 215));
        let lines: Vec<String> = if let Some(st) = v.video_stats {
            vec![
                format!("Video ID: {}", v.current_video.map(|c| c.video_id.as_str()).unwrap_or("-")),
                format!("Stream: {}x{}@{} ({}) · {} kbps", st.src_width, st.src_height, st.fps, st.codec, st.bitrate_kbps),
                format!("Output: {}x{} · {:.1} fps (dropped: {})", st.out_width, st.out_height, st.decoded_fps, st.dropped_frames),
                format!("Decoder: {} ({})", st.adapter_name, if st.is_gpu { "GPU DXVA" } else { "CPU E-Core" }),
                format!("Upscale: {} (HW VSR: {}) · HDR: {} (RTX HDR: {})", st.upscale_label, if st.vsr_hardware_active { "ON" } else { "OFF" }, if st.is_hdr { "HDR10" } else { "SDR" }, if st.rtx_hdr_active { "ON" } else { "OFF" }),
                format!("Gaming Auto-Mode: {} · {}", if v.is_gaming { "GAME DETECTED" } else { "Idle" }, v.active_plan.reason),
            ]
        } else {
            vec![
                "Initializing hardware video pipeline...".to_string(),
                format!("Plan: {}", v.active_plan.reason),
            ]
        };
        for (idx, line) in lines.iter().enumerate() {
            p.text(
                pos2(stats_r.left() + 10.0, stats_r.top() + 14.0 + idx as f32 * 21.0),
                egui::Align2::LEFT_CENTER,
                line,
                egui::FontId::monospace(11.0),
                Color32::from_rgb(230, 230, 230),
            );
        }
    }

    // 3. YouTube Hover Controls HUD (progress bar + transport + Settings Gear + PiP + Theater + Fullscreen!)
    let pointer_in = ui
        .ctx()
        .input(|i| i.pointer.hover_pos().map(|pt| vrect.contains(pt)).unwrap_or(false));
    if pointer_in || *v.player_menu_open || !v.is_playing {
        let hud_h = 68.0_f32;
        let hud_r = Rect::from_min_max(pos2(vrect.left(), vrect.bottom() - hud_h), vrect.max);
        let grad_r = Rect::from_min_max(pos2(vrect.left(), vrect.bottom() - 108.0), vrect.max);
        paint_vertical_gradient_scrim(
            p,
            grad_r,
            0,
            210,
            CornerRadius { nw: 0, ne: 0, sw: radius, se: radius },
        );

        // Fullscreen smooth gradient title header at top
        if is_fullscreen {
            if let Some(vid) = v.current_video {
                let top_r = Rect::from_min_max(vrect.min, pos2(vrect.right(), vrect.top() + 86.0));
                paint_vertical_gradient_scrim(p, top_r, 195, 0, CornerRadius::ZERO);
                p.text(
                    pos2(vrect.left() + 24.0, vrect.top() + 26.0),
                    egui::Align2::LEFT_CENTER,
                    &vid.title,
                    egui::FontId::proportional(19.0),
                    Color32::WHITE,
                );
                p.text(
                    pos2(vrect.left() + 24.0, vrect.top() + 48.0),
                    egui::Align2::LEFT_CENTER,
                    &vid.channel_name,
                    egui::FontId::proportional(13.0),
                    TEXT_SECONDARY,
                );
            }
        }

        // Interactive Red Scrubber Bar (with authentic desktop YouTube segmented chapters!)
        let bar_r = Rect::from_min_max(
            pos2(vrect.left() + 14.0, hud_r.top() + 4.0),
            pos2(vrect.right() - 14.0, hud_r.top() + 18.0),
        );
        let seek_resp = ui.interact(bar_r, ui.id().with(("yt_seek", is_fullscreen)), Sense::click_and_drag());
        let ty = bar_r.center().y;
        let bar_active = seek_resp.hovered() || seek_resp.dragged();
        let base_bh = if bar_active { 5.0 } else { 3.2 };
        let frac = if v.dur_secs > 0.1 {
            (v.pos_secs / v.dur_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let fx = bar_r.left() + bar_r.width() * frac;
        let buf_frac = v.video_buffered_frac.max(frac).clamp(0.0, 1.0);
        let buf_x = bar_r.left() + bar_r.width() * buf_frac;
        let hover_pt = ui.ctx().input(|i| i.pointer.hover_pos());
        let hover_x_opt = if bar_active {
            hover_pt.map(|pt| pt.x.clamp(bar_r.left(), bar_r.right()))
        } else {
            None
        };
        let hover_secs_opt = if bar_active && v.dur_secs > 0.1 {
            hover_pt.map(|pt| {
                let f = ((pt.x - bar_r.left()) / bar_r.width().max(1.0)).clamp(0.0, 1.0);
                f as f64 * v.dur_secs
            })
        } else {
            None
        };

        let chapters = v.watch_data.map(|wd| wd.chapters.as_slice()).unwrap_or(&[]);
        if chapters.len() >= 2 && v.dur_secs > 1.0 {
            // Segmented chapter bars with crisp 2.5px gaps, buffered light-gray load bar, hover highlight,
            // and YouTube's signature Red -> Magenta gradient played bar!
            let gap = 2.5_f32;
            for (ci, ch) in chapters.iter().enumerate() {
                let s0 = (ch.start_secs / v.dur_secs).clamp(0.0, 1.0) as f32;
                let s1 = chapters
                    .get(ci + 1)
                    .map(|n| (n.start_secs / v.dur_secs).clamp(0.0, 1.0) as f32)
                    .unwrap_or(1.0);
                let x0 = bar_r.left() + bar_r.width() * s0 + if ci > 0 { gap * 0.5 } else { 0.0 };
                let x1 = bar_r.left() + bar_r.width() * s1 - if ci + 1 < chapters.len() { gap * 0.5 } else { 0.0 };
                if x1 <= x0 + 0.5 {
                    continue;
                }
                let seg_hovered = hover_secs_opt
                    .map(|hs| {
                        hs >= ch.start_secs
                            && chapters.get(ci + 1).map(|n| hs < n.start_secs).unwrap_or(true)
                    })
                    .unwrap_or(false);
                let seg_h = if seg_hovered { 6.5 } else { base_bh };
                // 1. Unloaded dark charcoal track (stays dark gray even over bright video frames!)
                p.rect_filled(
                    Rect::from_min_max(pos2(x0, ty - seg_h * 0.5), pos2(x1, ty + seg_h * 0.5)),
                    CornerRadius::same(1),
                    Color32::from_rgba_unmultiplied(36, 36, 36, 215),
                );
                // 2. Loaded / buffered medium-gray track
                let bx1 = buf_x.clamp(x0, x1);
                if bx1 > x0 {
                    p.rect_filled(
                        Rect::from_min_max(pos2(x0, ty - seg_h * 0.5), pos2(bx1, ty + seg_h * 0.5)),
                        CornerRadius::same(1),
                        Color32::from_rgba_unmultiplied(132, 132, 132, 225),
                    );
                }
                // 3. Subtle hover preview highlight
                if let Some(hx) = hover_x_opt {
                    let hx1 = hx.clamp(x0, x1);
                    if hx1 > x0 {
                        p.rect_filled(
                            Rect::from_min_max(pos2(x0, ty - seg_h * 0.5), pos2(hx1, ty + seg_h * 0.5)),
                            CornerRadius::same(1),
                            Color32::from_rgba_unmultiplied(180, 180, 180, 110),
                        );
                    }
                }
                // 4. Played red->magenta gradient bar
                let fill_x1 = fx.clamp(x0, x1);
                if fill_x1 > x0 {
                    paint_yt_played_gradient_bar(p, x0, fill_x1, bar_r.left(), fx, ty, seg_h, 1);
                }
            }
        } else {
            // 1. Unloaded dark charcoal track (stays dark gray even over bright video frames!)
            p.rect_filled(
                Rect::from_min_max(pos2(bar_r.left(), ty - base_bh * 0.5), pos2(bar_r.right(), ty + base_bh * 0.5)),
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(36, 36, 36, 215),
            );
            // 2. Loaded / buffered medium-gray portion (exact YouTube buffered bar!)
            if buf_x > bar_r.left() {
                p.rect_filled(
                    Rect::from_min_max(pos2(bar_r.left(), ty - base_bh * 0.5), pos2(buf_x, ty + base_bh * 0.5)),
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(132, 132, 132, 225),
                );
            }
            // 3. Subtle hover preview highlight
            if let Some(hx) = hover_x_opt {
                if hx > bar_r.left() {
                    p.rect_filled(
                        Rect::from_min_max(pos2(bar_r.left(), ty - base_bh * 0.5), pos2(hx, ty + base_bh * 0.5)),
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(180, 180, 180, 110),
                    );
                }
            }
            // 4. Played red->magenta gradient bar
            paint_yt_played_gradient_bar(p, bar_r.left(), fx, bar_r.left(), fx, ty, base_bh, 2);
        }

        let dot_col = if frac > 0.02 { Color32::from_rgb(255, 20, 100) } else { YT_RED };
        p.circle_filled(pos2(fx, ty), if bar_active { 6.5 } else { 5.0 }, dot_col);
        if (seek_resp.clicked() || seek_resp.dragged()) && v.dur_secs > 0.1 {
            if let Some(pt) = seek_resp.interact_pointer_pos() {
                let f = ((pt.x - bar_r.left()) / bar_r.width().max(1.0)).clamp(0.0, 1.0);
                intents.push(UiIntent::SeekTo(f as f64 * v.dur_secs));
            }
        }
        if let (Some(pt), Some(hs)) = (hover_pt, hover_secs_opt) {
            let hover_ch = chapters
                .iter()
                .rev()
                .find(|c| hs >= c.start_secs)
                .map(|c| c.title.as_str());
            let time_txt = format_duration(hs as u64);

            // 1:1 YouTube Desktop 160x90 Storyboard Sprite Sheet Scrubbing Preview!
            let sb_frame = v
                .video_bundle
                .and_then(|b| b.storyboard.as_ref())
                .and_then(|sb| sb.frame_for_secs(hs, v.dur_secs));
            let pw = 160.0_f32;
            let ph = 90.0_f32;
            let cx = pt.x.clamp(bar_r.left() + pw * 0.5, bar_r.right() - pw * 0.5);
            let extra_h = if hover_ch.is_some() { 38.0 } else { 22.0 };
            let preview_r = Rect::from_min_size(
                pos2(cx - pw * 0.5, (ty - 14.0 - extra_h - ph).max(vrect.top() + 8.0)),
                vec2(pw, ph),
            );

            if let Some((sheet_url, [u0, v0, u1, v1])) = sb_frame {
                // Crisp dark backing + subtle shadow + 2px white YouTube border
                p.rect_filled(
                    preview_r.expand(2.0),
                    CornerRadius::same(8),
                    Color32::from_rgba_unmultiplied(0, 0, 0, 195),
                );
                if let Some(tex) = v.images.get_or_load_storyboard(&sheet_url) {
                    let uv = Rect::from_min_max(pos2(u0, v0), pos2(u1, v1));
                    p.image(tex.id(), preview_r, uv, Color32::WHITE);
                } else {
                    p.rect_filled(preview_r, CornerRadius::same(6), Color32::from_rgb(24, 24, 24));
                }
                p.rect_stroke(
                    preview_r,
                    CornerRadius::same(6),
                    Stroke::new(2.0_f32, Color32::from_rgb(245, 245, 245)),
                    egui::StrokeKind::Outside,
                );
            }

            if let Some(ch_title) = hover_ch {
                let ch_short = clamp_single_line(ch_title, 32);
                let tip_w = (ch_short.chars().count() as f32 * 6.8 + 16.0).clamp(84.0, 220.0);
                let tip_r = Rect::from_center_size(
                    pos2(cx.clamp(bar_r.left() + tip_w * 0.5, bar_r.right() - tip_w * 0.5), ty - 26.0),
                    vec2(tip_w, 34.0),
                );
                p.rect_filled(tip_r, CornerRadius::same(6), Color32::from_rgba_unmultiplied(15, 15, 15, 232));
                p.text(pos2(tip_r.center().x, tip_r.top() + 10.0), egui::Align2::CENTER_CENTER, ch_short, egui::FontId::proportional(11.5), Color32::WHITE);
                p.text(pos2(tip_r.center().x, tip_r.bottom() - 8.5), egui::Align2::CENTER_CENTER, time_txt, egui::FontId::proportional(11.0), TEXT_SECONDARY);
            } else {
                let tip_r = Rect::from_center_size(pos2(cx, ty - 18.0), vec2(52.0, 20.0));
                p.rect_filled(tip_r, CornerRadius::same(4), Color32::from_rgba_unmultiplied(15, 15, 15, 225));
                p.text(tip_r.center(), egui::Align2::CENTER_CENTER, time_txt, egui::FontId::proportional(11.5), Color32::WHITE);
            }
        }

        // Control Row
        let cy = hud_r.bottom() - 22.0;

        // Left: Play/Pause, Next, Volume, Time
        let pp_r = Rect::from_center_size(pos2(vrect.left() + 28.0, cy), Vec2::splat(32.0));
        let pp_resp = ui.interact(pp_r, ui.id().with(("yt_pp", is_fullscreen)), Sense::click());
        if pp_resp.hovered() {
            p.circle_filled(pp_r.center(), 15.0, Color32::from_rgba_unmultiplied(255, 255, 255, 34));
        }
        paint_icon(p, pp_r.center(), 16.0, if v.is_playing { Icon::Pause } else { Icon::Play }, Color32::WHITE);
        if pp_resp.clicked() { intents.push(UiIntent::TogglePlayPause); }

        let next_r = Rect::from_center_size(pos2(vrect.left() + 64.0, cy), Vec2::splat(32.0));
        let next_resp = ui.interact(next_r, ui.id().with(("yt_next", is_fullscreen)), Sense::click()).on_hover_text("Next video");
        if next_resp.hovered() {
            p.circle_filled(next_r.center(), 15.0, Color32::from_rgba_unmultiplied(255, 255, 255, 34));
        }
        paint_icon(p, next_r.center(), 15.0, Icon::Next, Color32::WHITE);
        if next_resp.clicked() { intents.push(UiIntent::PlayNext); }

        let vol_r = Rect::from_center_size(pos2(vrect.left() + 100.0, cy), Vec2::splat(32.0));
        let vol_resp = ui.interact(vol_r, ui.id().with(("yt_vol", is_fullscreen)), Sense::click()).on_hover_text("Mute (M)");
        let vol_ic = if v.settings.muted || v.settings.volume <= 0.001 {
            Icon::VolumeMute
        } else if v.settings.volume < 0.5 {
            Icon::VolumeLow
        } else {
            Icon::VolumeHigh
        };
        paint_icon(p, vol_r.center(), 15.0, vol_ic, Color32::WHITE);
        if vol_resp.clicked() { intents.push(UiIntent::ToggleMute); }

        // Inline sleek volume slider right beside speaker icon
        let vsl_r = Rect::from_min_size(pos2(vrect.left() + 120.0, cy - 8.0), vec2(66.0, 16.0));
        let vsl_resp = ui.interact(vsl_r, ui.id().with(("yt_vsl", is_fullscreen)), Sense::click_and_drag());
        let cur_v = if v.settings.muted { 0.0 } else { v.settings.volume.clamp(0.0, 1.0) };
        p.rect_filled(Rect::from_min_max(pos2(vsl_r.left(), cy - 1.5), pos2(vsl_r.right(), cy + 1.5)), CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, 70));
        let vfx = vsl_r.left() + vsl_r.width() * cur_v;
        p.rect_filled(Rect::from_min_max(pos2(vsl_r.left(), cy - 1.5), pos2(vfx, cy + 1.5)), CornerRadius::same(2), Color32::WHITE);
        p.circle_filled(pos2(vfx, cy), 5.0, Color32::WHITE);
        if vsl_resp.clicked() || vsl_resp.dragged() {
            if let Some(pt) = vsl_resp.interact_pointer_pos() {
                let nv = ((pt.x - vsl_r.left()) / vsl_r.width().max(1.0)).clamp(0.0, 1.0);
                intents.push(UiIntent::SetVolume(nv));
            }
        }

        // Timestamp inside subtle translucent dark YouTube pill
        let time_str = format!(
            "{} / {}",
            format_duration(v.pos_secs.max(0.0) as u64),
            format_duration(v.dur_secs.max(0.0) as u64)
        );
        let time_w = (time_str.len() as f32 * 6.8 + 18.0).max(76.0);
        let time_r = Rect::from_min_size(pos2(vrect.left() + 194.0, cy - 12.0), vec2(time_w, 24.0));
        p.rect_filled(time_r, CornerRadius::same(12), Color32::from_rgba_unmultiplied(15, 15, 15, 140));
        p.text(time_r.center(), egui::Align2::CENTER_CENTER, time_str, egui::FontId::proportional(12.0), Color32::from_rgb(241, 241, 241));

        // Current Chapter title right beside timestamp (exact youtube.com player bar!)
        if let Some(cur_ch) = chapters.iter().rev().find(|c| v.pos_secs >= c.start_secs) {
            let max_ch_w = (vrect.right() - 260.0 - (time_r.right() + 10.0)).max(0.0);
            if max_ch_w > 64.0 {
                let max_chars = ((max_ch_w / 7.0) as usize).clamp(8, 34);
                let ch_lbl = format!("•  {}  ›", clamp_single_line(&cur_ch.title, max_chars));
                p.text(
                    pos2(time_r.right() + 10.0, cy),
                    egui::Align2::LEFT_CENTER,
                    ch_lbl,
                    egui::FontId::proportional(12.0),
                    Color32::from_rgb(235, 235, 235),
                );
            }
        }

        // Right controls: Autoplay toggle, compact VSR/Quality badge, Settings Gear (with HD/4K tag), PiP, Theater, Fullscreen!
        let fs_r = Rect::from_center_size(pos2(vrect.right() - 24.0, cy), Vec2::splat(34.0));
        let fs_resp = ui.interact(fs_r, ui.id().with(("yt_fs", is_fullscreen)), Sense::click()).on_hover_text("Fullscreen (F)");
        if fs_resp.hovered() { p.circle_filled(fs_r.center(), 16.0, Color32::from_rgba_unmultiplied(255, 255, 255, 34)); }
        paint_icon(p, fs_r.center(), 15.5, if is_fullscreen { Icon::FullscreenExit } else { Icon::Fullscreen }, Color32::WHITE);
        if fs_resp.clicked() { intents.push(UiIntent::ToggleFullscreen); }

        let th_r = Rect::from_center_size(pos2(vrect.right() - 60.0, cy), Vec2::splat(34.0));
        let th_resp = ui.interact(th_r, ui.id().with(("yt_th", is_fullscreen)), Sense::click()).on_hover_text("Theater mode (T)");
        if th_resp.hovered() { p.circle_filled(th_r.center(), 16.0, Color32::from_rgba_unmultiplied(255, 255, 255, 34)); }
        paint_icon(p, th_r.center(), 15.5, Icon::Theater, if v.settings.theater_mode { YT_RED } else { Color32::WHITE });
        if th_resp.clicked() { intents.push(UiIntent::ToggleTheater); }

        let pip_r = Rect::from_center_size(pos2(vrect.right() - 96.0, cy), Vec2::splat(34.0));
        let pip_resp = ui.interact(pip_r, ui.id().with(("yt_pip", is_fullscreen)), Sense::click()).on_hover_text("Picture-in-Picture (Alt+P)");
        if pip_resp.hovered() { p.circle_filled(pip_r.center(), 16.0, Color32::from_rgba_unmultiplied(255, 255, 255, 34)); }
        paint_icon(p, pip_r.center(), 15.5, Icon::Pip, if v.pip_open { GREEN_OK } else { Color32::WHITE });
        if pip_resp.clicked() { intents.push(UiIntent::TogglePip); }

        // Settings Gear with authentic YouTube mini red HD / 4K / 8K badge!
        let gear_r = Rect::from_center_size(pos2(vrect.right() - 132.0, cy), Vec2::splat(34.0));
        let gear_resp = ui.interact(gear_r, ui.id().with(("yt_gear", is_fullscreen)), Sense::click()).on_hover_text("Settings (Quality, VSR Upscaling, HDR, Gaming Decode)");
        if gear_resp.hovered() || *v.player_menu_open {
            p.circle_filled(gear_r.center(), 16.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36));
        }
        paint_icon(p, gear_r.center(), 16.0, Icon::Settings, Color32::WHITE);
        if let Some(st) = v.video_stats {
            let mini_tag = if st.src_height >= 4000 {
                Some("8K")
            } else if st.src_height >= 2000 {
                Some("4K")
            } else if st.src_height >= 1000 {
                Some("HD")
            } else {
                None
            };
            if let Some(tag) = mini_tag {
                let tag_r = Rect::from_center_size(pos2(gear_r.right() - 4.0, gear_r.top() + 6.0), vec2(18.0, 11.0));
                p.rect_filled(tag_r, CornerRadius::same(2), YT_RED);
                p.text(tag_r.center(), egui::Align2::CENTER_CENTER, tag, egui::FontId::proportional(7.5), Color32::WHITE);
            }
        }
        if gear_resp.clicked() {
            *v.player_menu_open = !*v.player_menu_open;
            *v.player_menu_page = PlayerMenuPage::Root;
        }

        // Authentic YouTube Autoplay toggle pill right beside Settings Gear!
        let ap_r = Rect::from_center_size(pos2(vrect.right() - 174.0, cy), vec2(34.0, 18.0));
        let ap_resp = ui
            .interact(ap_r, ui.id().with(("yt_autoplay", is_fullscreen)), Sense::click())
            .on_hover_text(if v.settings.autoplay_next { "Autoplay is on" } else { "Autoplay is off" });
        p.rect_filled(
            ap_r,
            CornerRadius::same(9),
            if v.settings.autoplay_next {
                Color32::from_rgba_unmultiplied(255, 255, 255, 120)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 48)
            },
        );
        let knob_cx = if v.settings.autoplay_next { ap_r.right() - 9.0 } else { ap_r.left() + 9.0 };
        p.circle_filled(pos2(knob_cx, ap_r.center().y), 7.5, Color32::WHITE);
        paint_icon(
            p,
            pos2(knob_cx + if v.settings.autoplay_next { 0.5 } else { 0.0 }, ap_r.center().y),
            7.5,
            if v.settings.autoplay_next { Icon::Play } else { Icon::Pause },
            Color32::from_rgb(20, 20, 20),
        );
        if ap_resp.clicked() {
            intents.push(UiIntent::ToggleAutoplay);
        }

        // Sleek, compact live Upscaler / Quality status pill (clicks straight into Quality & Upscaling!)
        let (badge_txt, up_active_hw, up_active_any) = if let Some(st) = v.video_stats {
            if st.vsr_hardware_active {
                let short_vsr = if st.upscale_label.contains("Intel") { "Intel VSR" } else { "RTX VSR" };
                (format!("{} · {}", st.badge, short_vsr), true, true)
            } else if st.upscale_label != "Off" && v.settings.upscale_mode.is_enabled() {
                let short_up = if st.upscale_label.contains("CAS") { "CAS" } else { "Lanczos" };
                (format!("{} · {}", st.badge, short_up), false, true)
            } else {
                (st.badge.clone(), false, false)
            }
        } else {
            ("Auto".to_string(), false, false)
        };
        let badge_w = (badge_txt.len() as f32 * 6.3 + 22.0).clamp(52.0, 154.0);
        let q_r = Rect::from_center_size(pos2(ap_r.left() - badge_w * 0.5 - 10.0, cy), vec2(badge_w, 24.0));
        let q_resp = ui.interact(q_r, ui.id().with(("yt_qbadge", is_fullscreen)), Sense::click()).on_hover_text("Quality & Live Upscaler Status");
        let q_fill = if up_active_hw {
            if q_resp.hovered() || *v.player_menu_open { Color32::from_rgba_unmultiplied(24, 72, 42, 230) } else { Color32::from_rgba_unmultiplied(16, 48, 28, 205) }
        } else if up_active_any {
            if q_resp.hovered() || *v.player_menu_open { Color32::from_rgba_unmultiplied(26, 52, 78, 230) } else { Color32::from_rgba_unmultiplied(18, 36, 58, 205) }
        } else if q_resp.hovered() || *v.player_menu_open {
            Color32::from_rgba_unmultiplied(56, 56, 56, 225)
        } else {
            Color32::from_rgba_unmultiplied(24, 24, 24, 195)
        };
        let q_stroke = if up_active_hw {
            Color32::from_rgb(52, 211, 120)
        } else if up_active_any {
            Color32::from_rgb(80, 175, 255)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 55)
        };
        p.rect_filled(q_r, CornerRadius::same(12), q_fill);
        p.rect_stroke(q_r, CornerRadius::same(12), Stroke::new(1.0_f32, q_stroke), egui::StrokeKind::Inside);
        if up_active_hw || up_active_any {
            p.circle_filled(pos2(q_r.left() + 9.0, q_r.center().y), 3.0, q_stroke);
            p.text(pos2(q_r.left() + 16.0, q_r.center().y), egui::Align2::LEFT_CENTER, &badge_txt, egui::FontId::proportional(11.0), Color32::WHITE);
        } else {
            p.text(q_r.center(), egui::Align2::CENTER_CENTER, &badge_txt, egui::FontId::proportional(11.0), Color32::WHITE);
        }
        if q_resp.clicked() {
            if *v.player_menu_open && *v.player_menu_page == PlayerMenuPage::Quality {
                *v.player_menu_open = false;
            } else {
                *v.player_menu_open = true;
                *v.player_menu_page = PlayerMenuPage::Quality;
            }
        }

        // Authentic YouTube Multi-Level Player Settings / Quality / Upscaling Popup Menu!
        if *v.player_menu_open {
            render_player_settings_popup(ui.ctx(), gear_r, q_r, v, intents);
        }
    }
}

fn render_player_settings_popup(
    ctx: &egui::Context,
    gear_r: Rect,
    q_r: Rect,
    v: &mut ViewCtx<'_>,
    intents: &mut Vec<UiIntent>,
) {
    let menu_w = 296.0_f32;
    let screen = ctx.screen_rect();
    let max_menu_h = (screen.height() - 100.0).max(280.0);
    let menu_h_est = match *v.player_menu_page {
        PlayerMenuPage::Quality => 475.0_f32.min(max_menu_h),
        PlayerMenuPage::Root => 296.0_f32.min(max_menu_h),
        _ => 260.0_f32.min(max_menu_h),
    };
    let mx = (gear_r.right() - menu_w).clamp(12.0, (screen.right() - menu_w - 12.0).max(12.0));
    let my = (gear_r.top() - menu_h_est - 10.0).clamp(12.0, (screen.bottom() - menu_h_est - 12.0).max(12.0));

    let area = egui::Area::new(egui::Id::new("yt_player_settings_popup"))
        .order(egui::Order::Tooltip)
        .fade_in(false)
        .fixed_pos(pos2(mx, my))
        .show(ctx, |ui| {
            Frame::new()
                .fill(Color32::from_rgba_unmultiplied(24, 24, 24, 244))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(58, 58, 58)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    ui.set_width(menu_w - 16.0);
                    match *v.player_menu_page {
                        PlayerMenuPage::Root => {
                            let cur_q = v.video_stats.map(|s| s.badge.as_str()).unwrap_or("Auto");
                            if settings_menu_row(ui, Icon::Sliders, "Quality", &format!("{} ({cur_q})", v.settings.video_quality.label().split(' ').next().unwrap_or("Auto"))) {
                                *v.player_menu_page = PlayerMenuPage::Quality;
                            }
                            if settings_menu_row(ui, Icon::Sparkles, "Video Upscaling", v.settings.upscale_mode.label()) {
                                *v.player_menu_page = PlayerMenuPage::Upscaling;
                            }
                            if settings_menu_row(ui, Icon::Sparkles, "HDR", v.settings.hdr_mode.label()) {
                                *v.player_menu_page = PlayerMenuPage::Hdr;
                            }
                            if settings_menu_row(ui, Icon::Settings, "Decode Mode", if v.is_gaming { "Gaming -> iGPU" } else { v.settings.decode_mode.label().split(' ').next().unwrap_or("Auto") }) {
                                *v.player_menu_page = PlayerMenuPage::DecodeMode;
                            }
                            if settings_menu_row(ui, Icon::Playlist, "Codec", v.settings.codec_preference.label().split(' ').next().unwrap_or("Auto")) {
                                *v.player_menu_page = PlayerMenuPage::Codec;
                            }
                            let spd_lbl = if (v.settings.playback_speed - 1.0).abs() < 0.01 {
                                "Normal".to_string()
                            } else {
                                format!("{:.2}x", v.settings.playback_speed)
                            };
                            if settings_menu_row(ui, Icon::Speed, "Playback speed", &spd_lbl) {
                                *v.player_menu_page = PlayerMenuPage::Speed;
                            }
                            ui.separator();
                            if settings_menu_toggle(ui, "Autoplay", v.settings.autoplay_next) {
                                intents.push(UiIntent::ToggleAutoplay);
                            }
                            if settings_menu_toggle(ui, "Stats for Nerds", v.settings.show_stats_for_nerds) {
                                intents.push(UiIntent::ToggleStatsForNerds);
                            }
                        }
                        PlayerMenuPage::Quality => {
                            if submenu_header(ui, "Quality & Upscaling") {
                                *v.player_menu_page = PlayerMenuPage::Root;
                            }
                            // Live active upscaler telemetry status inside Quality menu!
                            if let Some(st) = v.video_stats {
                                let upscaling = st.out_height > st.src_height && st.src_height > 0;
                                let (dot_col, status_txt) = if st.vsr_hardware_active && upscaling {
                                    (GREEN_ACTIVE, format!("Active: {} ({}p → {}p)", st.upscale_label, st.src_height, st.out_height))
                                } else if st.vsr_hardware_active {
                                    (GREEN_ACTIVE, format!("Active: {} (Enhancing)", st.upscale_label))
                                } else if st.upscale_label != "Off" && v.settings.upscale_mode.is_enabled() {
                                    if upscaling {
                                        (GREEN_OK, format!("Active: {} ({}p → {}p)", st.upscale_label, st.src_height, st.out_height))
                                    } else {
                                        (GREEN_OK, format!("Active: {}", st.upscale_label))
                                    }
                                } else {
                                    (TEXT_MUTED, "Upscaling: Off (Native)".to_string())
                                };
                                ui.horizontal(|ui| {
                                    let (dr, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                                    ui.painter().circle_filled(dr.center(), 3.5, dot_col);
                                    ui.label(RichText::new(status_txt).size(11.5).strong().color(dot_col));
                                });
                                if st.rtx_hdr_active {
                                    ui.label(RichText::new("  • NVIDIA RTX Video HDR active").size(11.0).color(Color32::from_rgb(255, 204, 77)));
                                }
                                ui.add_space(4.0);
                            }
                            // Direct toggles RIGHT INSIDE the Quality Selector Menu (per user request!)
                            let up_on = v.settings.upscale_mode.is_enabled();
                            if settings_menu_toggle(
                                ui,
                                &format!("Video Upscaling ({})", v.settings.upscale_mode.label()),
                                up_on,
                            ) {
                                let next = if up_on { UpscaleMode::Off } else { UpscaleMode::Auto };
                                intents.push(UiIntent::SetUpscaleMode(next));
                            }
                            if settings_menu_toggle(
                                ui,
                                "Auto res by PiP size",
                                v.settings.pip.auto_res_by_pip_size,
                            ) {
                                v.settings.pip.auto_res_by_pip_size = !v.settings.pip.auto_res_by_pip_size;
                                intents.push(UiIntent::PipSettingsChanged);
                            }
                            ui.separator();

                            ScrollArea::vertical()
                                .drag_to_scroll(false)
                                .max_height((menu_h_est - 165.0).clamp(160.0, 340.0))
                                .show(ui, |ui| {
                                // Auto (Smart PiP / Window)
                                let cur_badge = v.video_stats.map(|s| s.badge.clone()).unwrap_or_default();
                                let auto_lbl = if cur_badge.is_empty() {
                                    "Auto (Smart Viewport / PiP)".to_string()
                                } else {
                                    format!("Auto ({cur_badge})")
                                };
                                if radio_menu_row(ui, &auto_lbl, v.settings.video_quality == VideoQuality::Auto) {
                                    *v.player_menu_open = false;
                                    intents.push(UiIntent::SetVideoQuality(VideoQuality::Auto));
                                }

                                // ALL resolutions available on this video (including 8K, 4K, 1440p, 1080p Premium, 1080p..144p!)
                                let avail: Vec<(VideoQuality, String)> = v
                                    .video_bundle
                                    .map(|b| b.available_qualities())
                                    .filter(|list| !list.is_empty())
                                    .unwrap_or_else(|| {
                                        VideoQuality::ALL_MANUAL
                                            .iter()
                                            .map(|&q| (q, q.label().to_string()))
                                            .collect()
                                    });
                                for (q, lbl) in avail {
                                    if radio_menu_row(ui, &lbl, v.settings.video_quality == q) {
                                        *v.player_menu_open = false;
                                        intents.push(UiIntent::SetVideoQuality(q));
                                    }
                                }
                            });
                        }
                        PlayerMenuPage::Upscaling => {
                            if submenu_header(ui, "Video Upscaling") {
                                *v.player_menu_page = PlayerMenuPage::Root;
                            }
                            for mode in [
                                UpscaleMode::Auto,
                                UpscaleMode::NvidiaVsr,
                                UpscaleMode::IntelVsr,
                                UpscaleMode::FidelityFxCas,
                                UpscaleMode::SharpLanczos,
                                UpscaleMode::Off,
                            ] {
                                if radio_menu_row(ui, mode.label(), v.settings.upscale_mode == mode) {
                                    intents.push(UiIntent::SetUpscaleMode(mode));
                                }
                            }
                        }
                        PlayerMenuPage::Hdr => {
                            if submenu_header(ui, "HDR Processing") {
                                *v.player_menu_page = PlayerMenuPage::Root;
                            }
                            for mode in [HdrMode::Auto, HdrMode::NvidiaRtxHdr, HdrMode::Hdr10ToneMap, HdrMode::Off] {
                                if radio_menu_row(ui, mode.label(), v.settings.hdr_mode == mode) {
                                    intents.push(UiIntent::SetHdrMode(mode));
                                }
                            }
                        }
                        PlayerMenuPage::DecodeMode => {
                            if submenu_header(ui, "Decode Mode") {
                                *v.player_menu_page = PlayerMenuPage::Root;
                            }
                            for mode in [
                                DecodeMode::AutoGamingAware,
                                DecodeMode::PreferIgpu,
                                DecodeMode::PreferDgpu,
                                DecodeMode::CpuEfficiency,
                            ] {
                                if radio_menu_row(ui, mode.label(), v.settings.decode_mode == mode) {
                                    intents.push(UiIntent::SetDecodeMode(mode));
                                }
                            }
                        }
                        PlayerMenuPage::Codec => {
                            if submenu_header(ui, "Preferred Codec") {
                                *v.player_menu_page = PlayerMenuPage::Root;
                            }
                            for pref in [
                                CodecPreference::AutoEfficient,
                                CodecPreference::PreferAv1,
                                CodecPreference::PreferVp9,
                                CodecPreference::PreferH264,
                            ] {
                                if radio_menu_row(ui, pref.label(), v.settings.codec_preference == pref) {
                                    intents.push(UiIntent::SetCodecPref(pref));
                                }
                            }
                        }
                        PlayerMenuPage::Speed => {
                            if submenu_header(ui, "Playback speed") {
                                *v.player_menu_page = PlayerMenuPage::Root;
                            }
                            for spd in [0.25_f32, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0] {
                                let lbl = if (spd - 1.0).abs() < 0.01 {
                                    "Normal".to_string()
                                } else {
                                    format!("{spd:.2}x")
                                };
                                if radio_menu_row(ui, &lbl, (v.settings.playback_speed - spd).abs() < 0.01) {
                                    intents.push(UiIntent::SetPlaybackSpeed(spd));
                                }
                            }
                        }
                    }
                });
        });

    if ctx.input(|i| i.pointer.any_pressed()) {
        if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
            if !gear_r.contains(pt) && !q_r.contains(pt) && !area.response.rect.contains(pt) {
                *v.player_menu_open = false;
            }
        }
    }
}

fn submenu_header(ui: &mut Ui, title: &str) -> bool {
    let mut back = false;
    ui.horizontal(|ui| {
        if ui.button(RichText::new("←").size(14.0).color(TEXT_PRIMARY)).clicked() {
            back = true;
        }
        ui.label(RichText::new(title).size(13.5).strong().color(TEXT_PRIMARY));
    });
    ui.separator();
    back
}

fn settings_menu_row(ui: &mut Ui, icon: Icon, left: &str, right: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 22));
    }
    paint_icon(ui.painter(), pos2(rect.left() + 14.0, rect.center().y), 14.5, icon, TEXT_PRIMARY);
    ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), egui::Align2::LEFT_CENTER, left, egui::FontId::proportional(13.0), TEXT_PRIMARY);
    ui.painter().text(pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, format!("{right} ›"), egui::FontId::proportional(12.0), TEXT_SECONDARY);
    resp.clicked()
}

fn settings_menu_toggle(ui: &mut Ui, label: &str, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 22));
    }
    ui.painter().text(pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), TEXT_PRIMARY);
    let pill = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(32.0, 16.0));
    ui.painter().rect_filled(pill, CornerRadius::same(8), if on { YT_RED } else { Color32::from_rgb(80, 80, 80) });
    let knob_x = if on { pill.right() - 8.0 } else { pill.left() + 8.0 };
    ui.painter().circle_filled(pos2(knob_x, pill.center().y), 6.0, Color32::WHITE);
    resp.clicked()
}

fn radio_menu_row(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 22));
    }
    if selected {
        paint_icon(ui.painter(), pos2(rect.left() + 12.0, rect.center().y), 12.0, Icon::Check, Color32::WHITE);
    }
    ui.painter().text(
        pos2(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if selected { Color32::WHITE } else { TEXT_SECONDARY },
    );
    resp.clicked()
}

fn render_watch_metadata_and_comments(
    ui: &mut Ui,
    width: f32,
    v: &mut ViewCtx<'_>,
    intents: &mut Vec<UiIntent>,
) {
    let Some(vid) = v.current_video else { return };
    let title = v.watch_data.map(|w| w.video.title.as_str()).unwrap_or(&vid.title);
    ui.add(egui::Label::new(RichText::new(title).size(20.0).strong().color(TEXT_PRIMARY)).wrap());
    ui.add_space(10.0);

    // Channel info + Subscribe pill (left) | Action Pills (right)
    let channel_name = v.watch_data.map(|w| w.video.channel_name.as_str()).unwrap_or(&vid.channel_name);
    let channel_id = v.watch_data.and_then(|w| w.video.channel_id.clone()).or_else(|| vid.channel_id.clone());
    let channel_av = v.watch_data.and_then(|w| w.video.channel_avatar_url.as_deref()).or(vid.channel_avatar_url.as_deref());
    let sub_count = v.watch_data.and_then(|w| w.subscriber_count.as_deref());
    let is_sub = v.watch_data.map(|w| w.is_subscribed).unwrap_or(false);
    let like_cnt = v.watch_data.and_then(|w| w.like_count_text.as_deref()).unwrap_or("Like");
    let is_liked = vid.is_liked.unwrap_or(false);
    let is_disliked = vid.is_disliked.unwrap_or(false);
    let is_dl = v.offline.is_downloaded(&vid.video_id);
    let in_wl = v.settings.watch_later.iter().any(|x| x.video_id == vid.video_id);

    // Channel info + Subscribe (LEFT) | Action Pills (RIGHT-ALIGNED to player edge — exact youtube.com!)
    ui.allocate_ui_with_layout(
        vec2(width, 44.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            let av = v.images.get_or_load_row(None, channel_av);
            if draw_avatar_circle(ui, av.as_ref(), 40.0, channel_name).clicked() {
                if let Some(ref cid) = channel_id {
                    intents.push(UiIntent::OpenChannel(cid.clone()));
                }
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if ui
                    .add(egui::Label::new(RichText::new(channel_name).size(15.0).strong().color(TEXT_PRIMARY)).sense(Sense::click()))
                    .clicked()
                {
                    if let Some(ref cid) = channel_id {
                        intents.push(UiIntent::OpenChannel(cid.clone()));
                    }
                }
                if let Some(sc) = sub_count {
                    ui.label(RichText::new(sc).size(12.0).color(TEXT_SECONDARY));
                }
            });

            ui.add_space(6.0);
            let sub_btn = egui::Button::new(
                RichText::new(if is_sub { "Subscribed" } else { "Subscribe" })
                    .size(13.5)
                    .strong()
                    .color(if is_sub { TEXT_PRIMARY } else { Color32::BLACK }),
            )
            .fill(if is_sub { BG_CHIP } else { TEXT_PRIMARY })
            .corner_radius(CornerRadius::same(18))
            .min_size(vec2(96.0, 36.0));
            if ui.add(sub_btn).clicked() {
                if let Some(cid) = channel_id {
                    intents.push(UiIntent::ToggleSubscribe {
                        channel_id: cid,
                        subscribe: !is_sub,
                    });
                }
            }

            // Right-aligned Action Pills (right-to-left order: Download, Save, PiP icon, Share, Like|Dislike)
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // Download pill
                let dl_lbl = match v.offline.status_of(&vid.video_id) {
                    Some(DownloadStatus::Downloading { .. }) => "Downloading...",
                    _ if is_dl => "Downloaded",
                    _ => "Download",
                };
                if yt_icon_pill_btn(
                    ui,
                    if is_dl { Icon::Check } else { Icon::Downloads },
                    dl_lbl,
                    is_dl,
                    "Download for offline viewing",
                )
                .clicked()
                    && !is_dl
                {
                    intents.push(UiIntent::DownloadVideo(vid.clone()));
                }

                // Save (Watch Later) pill
                if yt_icon_pill_btn(
                    ui,
                    if in_wl { Icon::Check } else { Icon::SaveList },
                    if in_wl { "Saved" } else { "Save" },
                    in_wl,
                    "Save to Watch later",
                )
                .clicked()
                {
                    intents.push(UiIntent::ToggleWatchLater(vid.clone()));
                }

                // Picture-in-Picture icon-only circular pill (NO "PiP" text!)
                {
                    let (pr, presp) = ui.allocate_exact_size(vec2(38.0, 36.0), Sense::click());
                    let presp = presp.on_hover_text(if v.pip_open {
                        "Exit Picture-in-Picture (Alt+P)"
                    } else {
                        "Picture-in-Picture (Alt+P)"
                    });
                    let fill = if v.pip_open {
                        Color32::from_rgb(20, 60, 38)
                    } else if presp.hovered() {
                        BG_CHIP_HOVER
                    } else {
                        BG_CHIP
                    };
                    ui.painter().rect_filled(pr, CornerRadius::same(18), fill);
                    if v.pip_open {
                        ui.painter().rect_stroke(pr, CornerRadius::same(18), Stroke::new(1.0_f32, GREEN_ACTIVE), egui::StrokeKind::Inside);
                    }
                    paint_icon(
                        ui.painter(),
                        pr.center(),
                        17.0,
                        Icon::Pip,
                        if v.pip_open { GREEN_ACTIVE } else { TEXT_PRIMARY },
                    );
                    if presp.clicked() {
                        intents.push(UiIntent::TogglePip);
                    }
                }

                // Share pill
                if yt_icon_pill_btn(ui, Icon::Share, "Share", false, "Share video").clicked() {
                    intents.push(UiIntent::OpenShareModal(vid.clone()));
                }

                // Combined split Like | Dislike pill
                {
                    let like_lbl = format!("  {like_cnt}");
                    let like_w = (like_cnt.len() as f32 * 7.2 + 44.0).clamp(68.0, 124.0);
                    let total_w = like_w + 46.0;
                    let (pill_r, _) = ui.allocate_exact_size(vec2(total_w, 36.0), Sense::hover());
                    let left_r = Rect::from_min_max(pill_r.min, pos2(pill_r.left() + like_w, pill_r.bottom()));
                    let right_r = Rect::from_min_max(pos2(pill_r.left() + like_w, pill_r.top()), pill_r.max);
                    let left_resp = ui.interact(left_r, ui.id().with("yt_watch_like"), Sense::click()).on_hover_text("I like this");
                    let right_resp = ui.interact(right_r, ui.id().with("yt_watch_dislike"), Sense::click()).on_hover_text("I dislike this");
                    let p = ui.painter();
                    p.rect_filled(pill_r, CornerRadius::same(18), BG_CHIP);
                    if left_resp.hovered() {
                        p.rect_filled(left_r, CornerRadius { nw: 18, sw: 18, ne: 0, se: 0 }, BG_CHIP_HOVER);
                    }
                    if right_resp.hovered() {
                        p.rect_filled(right_r, CornerRadius { nw: 0, sw: 0, ne: 18, se: 18 }, BG_CHIP_HOVER);
                    }
                    p.line_segment(
                        [pos2(left_r.right(), pill_r.top() + 8.0), pos2(left_r.right(), pill_r.bottom() - 8.0)],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 42)),
                    );
                    paint_icon(
                        p,
                        pos2(left_r.left() + 20.0, left_r.center().y),
                        16.0,
                        if is_liked { Icon::ThumbUpFilled } else { Icon::ThumbUp },
                        if is_liked { Color32::WHITE } else { TEXT_PRIMARY },
                    );
                    p.text(
                        pos2(left_r.left() + 32.0, left_r.center().y),
                        egui::Align2::LEFT_CENTER,
                        &like_lbl,
                        egui::FontId::proportional(13.0),
                        if is_liked { Color32::WHITE } else { TEXT_PRIMARY },
                    );
                    paint_icon(
                        p,
                        right_r.center(),
                        16.0,
                        if is_disliked { Icon::ThumbDownFilled } else { Icon::ThumbDown },
                        if is_disliked { Color32::WHITE } else { TEXT_PRIMARY },
                    );
                    if left_resp.clicked() {
                        intents.push(UiIntent::ToggleLike(vid.clone()));
                    }
                    if right_resp.clicked() {
                        intents.push(UiIntent::ToggleDislike(vid.clone()));
                    }
                }
            });
        },
    );

    ui.add_space(14.0);

    // Description Card (expandable, exact YouTube rounded `#272727` card + clickable chapters!)
    Frame::new()
        .fill(BG_CHIP)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width((width - 28.0).max(200.0));
            let views = v
                .watch_data
                .and_then(|w| w.video.view_count_text.as_deref())
                .or(vid.view_count_text.as_deref())
                .unwrap_or("");
            let date = v
                .watch_data
                .and_then(|w| w.date_text.as_deref())
                .or(vid.published_text.as_deref())
                .unwrap_or("");
            ui.label(
                RichText::new(format!("{views}   {date}").trim())
                    .size(13.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(6.0);
            let desc = v
                .watch_data
                .map(|w| w.full_description.as_str())
                .unwrap_or("");
            let shown = if *v.watch_desc_expanded || desc.len() <= 240 {
                desc.to_string()
            } else {
                let mut end = 240.min(desc.len());
                while !desc.is_char_boundary(end) {
                    end -= 1;
                }
                format!("{}...", &desc[..end])
            };
            if !shown.is_empty() {
                render_rich_description(ui, &shown, intents);
            }
            if let Some(wd) = v.watch_data {
                if !wd.chapters.is_empty() && *v.watch_desc_expanded {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Chapters").size(13.5).strong().color(TEXT_PRIMARY));
                    for ch in &wd.chapters {
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(format!("{}  {}", ch.time_text, ch.title))
                                        .size(13.0)
                                        .color(GREEN_OK),
                                )
                                .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            intents.push(UiIntent::SeekTo(ch.start_secs));
                        }
                    }
                }
            }
            if desc.len() > 240 {
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::Label::new(
                            RichText::new(if *v.watch_desc_expanded { "Show less" } else { "...more" })
                                .size(13.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        )
                        .sense(Sense::click()),
                    )
                    .clicked()
                {
                    *v.watch_desc_expanded = !*v.watch_desc_expanded;
                }
            }
        });

    ui.add_space(20.0);

    // Comments Section Header (bold count + `Sort by` toggle — exact youtube.com!)
    let comment_hdr = v
        .watch_data
        .and_then(|w| w.comment_count_text.clone())
        .unwrap_or_else(|| {
            let n = v.watch_data.map(|w| w.comments.len()).unwrap_or(0);
            if n > 0 { format!("{n} Comments") } else { "Comments".to_string() }
        });
    ui.horizontal(|ui| {
        ui.label(RichText::new(comment_hdr).size(19.0).strong().color(TEXT_PRIMARY));
        ui.add_space(20.0);
        let sort_lbl = if v.comment_sort_newest { "Sort by: Newest" } else { "Sort by" };
        let (sr, sresp) = ui.allocate_exact_size(vec2(if v.comment_sort_newest { 126.0 } else { 80.0 }, 28.0), Sense::click());
        if sresp.hovered() {
            ui.painter().rect_filled(sr, CornerRadius::same(14), BG_CHIP);
        }
        paint_icon(ui.painter(), pos2(sr.left() + 14.0, sr.center().y), 15.0, Icon::Sort, TEXT_PRIMARY);
        ui.painter().text(pos2(sr.left() + 28.0, sr.center().y), egui::Align2::LEFT_CENTER, sort_lbl, egui::FontId::proportional(13.5), TEXT_PRIMARY);
        if sresp.clicked() {
            intents.push(UiIntent::ToggleCommentSort);
        }
    });
    ui.add_space(16.0);

    // 1:1 YouTube Desktop "Add a comment..." Composer (40x40 user avatar + bottom-border input + Cancel / Comment blue pill!)
    {
        let acct = v.settings.account_info.as_ref();
        let my_av = acct
            .and_then(|a| a.avatar_url.as_deref())
            .and_then(|u| v.images.get_or_load_row(None, Some(u)));
        let my_name = acct.map(|a| a.name.as_str()).unwrap_or("You");

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let _ = draw_avatar_circle(ui, my_av.as_ref(), 40.0, my_name);
            ui.vertical(|ui| {
                let input_w = (width - 58.0).max(200.0);
                ui.set_width(input_w);
                let resp = ui.add(
                    egui::TextEdit::singleline(v.comment_draft)
                        .frame(false)
                        .desired_width(input_w)
                        .hint_text("Add a comment..."),
                );
                if resp.gained_focus() || resp.has_focus() {
                    *v.comment_focused = true;
                }
                let line_col = if resp.has_focus() {
                    Color32::from_rgb(241, 241, 241)
                } else {
                    Color32::from_rgb(63, 63, 63)
                };
                let line_w = if resp.has_focus() { 2.0_f32 } else { 1.0_f32 };
                let y = resp.rect.bottom() + 4.0;
                ui.painter().line_segment(
                    [pos2(resp.rect.left(), y), pos2(resp.rect.left() + input_w, y)],
                    Stroke::new(line_w, line_col),
                );

                let enter_submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if *v.comment_focused || !v.comment_draft.is_empty() {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        // Quick emoji strip
                        for em in ["😀", "🔥", "❤️", "😂", "👍", "💯"] {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(em).size(14.0))
                                        .fill(Color32::TRANSPARENT)
                                        .min_size(vec2(26.0, 26.0)),
                                )
                                .clicked()
                            {
                                v.comment_draft.push_str(em);
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let can_post = !v.comment_draft.trim().is_empty();
                            let post_btn = egui::Button::new(
                                RichText::new("Comment")
                                    .size(13.5)
                                    .strong()
                                    .color(if can_post {
                                        Color32::from_rgb(15, 15, 15)
                                    } else {
                                        TEXT_MUTED
                                    }),
                            )
                            .fill(if can_post {
                                Color32::from_rgb(62, 166, 255)
                            } else {
                                BG_CHIP
                            })
                            .corner_radius(CornerRadius::same(18))
                            .min_size(vec2(92.0, 36.0));
                            if ui.add_enabled(can_post, post_btn).clicked() || (enter_submit && can_post) {
                                let txt = v.comment_draft.trim().to_string();
                                v.comment_draft.clear();
                                *v.comment_focused = false;
                                intents.push(UiIntent::PostComment(txt));
                            }
                            ui.add_space(8.0);
                            let cancel_btn = egui::Button::new(
                                RichText::new("Cancel").size(13.5).strong().color(TEXT_PRIMARY),
                            )
                            .fill(Color32::TRANSPARENT)
                            .corner_radius(CornerRadius::same(18))
                            .min_size(vec2(72.0, 36.0));
                            if ui.add(cancel_btn).clicked() {
                                v.comment_draft.clear();
                                *v.comment_focused = false;
                            }
                        });
                    });
                }
            });
        });
    }
    ui.add_space(20.0);

    if v.watch_loading {
        ui.label(RichText::new("Loading comments...").size(13.0).color(TEXT_SECONDARY));
    } else if let Some(wd) = v.watch_data {
        if wd.comments.is_empty() {
            ui.label(RichText::new("No comments yet. Be the first to comment!").size(13.0).color(TEXT_MUTED));
        } else {
            let mut order: Vec<usize> = (0..wd.comments.len().min(40)).collect();
            if v.comment_sort_newest {
                order.reverse();
            }
            for idx in order {
                let c = &wd.comments[idx];
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let av = v.images.get_or_load_row(None, c.author_avatar_url.as_deref());
                    let _ = draw_avatar_circle(ui, av.as_ref(), 40.0, &c.author);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.set_max_width((width - 60.0).max(200.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&c.author).size(13.0).strong().color(TEXT_PRIMARY));
                            if !c.published_text.is_empty() {
                                ui.label(RichText::new(&c.published_text).size(12.0).color(TEXT_SECONDARY));
                            }
                            if c.is_pinned {
                                Frame::new()
                                    .fill(BG_CHIP)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Pinned").size(10.5).color(TEXT_SECONDARY));
                                    });
                            }
                        });
                        ui.add(egui::Label::new(RichText::new(&c.text).size(13.5).color(TEXT_PRIMARY)).wrap());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (lr, lresp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                            if lresp.hovered() {
                                ui.painter().circle_filled(lr.center(), 14.0, BG_CHIP);
                            }
                            paint_icon(
                                ui.painter(),
                                lr.center(),
                                14.0,
                                if c.is_liked { Icon::ThumbUpFilled } else { Icon::ThumbUp },
                                if c.is_liked { Color32::WHITE } else { TEXT_PRIMARY },
                            );
                            if lresp.clicked() {
                                intents.push(UiIntent::ToggleCommentLike { comment_idx: idx, is_like: true });
                            }
                            if !c.like_count.is_empty() {
                                ui.label(RichText::new(&c.like_count).size(12.0).color(TEXT_SECONDARY));
                            }
                            let (dr, dresp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                            if dresp.hovered() {
                                ui.painter().circle_filled(dr.center(), 14.0, BG_CHIP);
                            }
                            paint_icon(
                                ui.painter(),
                                dr.center(),
                                14.0,
                                if c.is_disliked { Icon::ThumbDownFilled } else { Icon::ThumbDown },
                                if c.is_disliked { Color32::WHITE } else { TEXT_PRIMARY },
                            );
                            if dresp.clicked() {
                                intents.push(UiIntent::ToggleCommentLike { comment_idx: idx, is_like: false });
                            }
                            let reply_btn = egui::Button::new(
                                RichText::new("Reply").size(12.0).strong().color(TEXT_PRIMARY),
                            )
                            .fill(Color32::TRANSPARENT)
                            .corner_radius(CornerRadius::same(14))
                            .min_size(vec2(52.0, 28.0));
                            if ui.add(reply_btn).clicked() {
                                if *v.reply_target_idx == Some(idx) {
                                    *v.reply_target_idx = None;
                                    v.reply_draft.clear();
                                } else {
                                    *v.reply_target_idx = Some(idx);
                                    v.reply_draft.clear();
                                }
                            }
                        });

                        // Inline 1:1 Reply Composer under this comment
                        if *v.reply_target_idx == Some(idx) {
                            ui.add_space(6.0);
                            let acct = v.settings.account_info.as_ref();
                            let my_av = acct
                                .and_then(|a| a.avatar_url.as_deref())
                                .and_then(|u| v.images.get_or_load_row(None, Some(u)));
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                let _ = draw_avatar_circle(
                                    ui,
                                    my_av.as_ref(),
                                    24.0,
                                    acct.map(|a| a.name.as_str()).unwrap_or("You"),
                                );
                                ui.vertical(|ui| {
                                    let rw = (width - 104.0).max(180.0);
                                    let rresp = ui.add(
                                        egui::TextEdit::singleline(v.reply_draft)
                                            .frame(false)
                                            .desired_width(rw)
                                            .hint_text("Add a reply..."),
                                    );
                                    let ry = rresp.rect.bottom() + 3.0;
                                    ui.painter().line_segment(
                                        [pos2(rresp.rect.left(), ry), pos2(rresp.rect.left() + rw, ry)],
                                        Stroke::new(1.5_f32, Color32::from_rgb(200, 200, 200)),
                                    );
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        let can_rep = !v.reply_draft.trim().is_empty();
                                        let enter_rep = rresp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new("Cancel").size(12.5).strong().color(TEXT_PRIMARY))
                                                    .fill(Color32::TRANSPARENT)
                                                    .corner_radius(CornerRadius::same(16)),
                                            )
                                            .clicked()
                                        {
                                            *v.reply_target_idx = None;
                                            v.reply_draft.clear();
                                        }
                                        let rb = egui::Button::new(
                                            RichText::new("Reply")
                                                .size(12.5)
                                                .strong()
                                                .color(if can_rep { Color32::from_rgb(15, 15, 15) } else { TEXT_MUTED }),
                                        )
                                        .fill(if can_rep { Color32::from_rgb(62, 166, 255) } else { BG_CHIP })
                                        .corner_radius(CornerRadius::same(16))
                                        .min_size(vec2(68.0, 30.0));
                                        if ui.add_enabled(can_rep, rb).clicked() || (enter_rep && can_rep) {
                                            let rtxt = v.reply_draft.trim().to_string();
                                            v.reply_draft.clear();
                                            *v.reply_target_idx = None;
                                            intents.push(UiIntent::PostCommentReply {
                                                comment_idx: idx,
                                                text: rtxt,
                                            });
                                        }
                                    });
                                });
                            });
                        }

                        // Expandable Replies toggle & indented reply list
                        let has_replies_btn = c.reply_count.is_some() || !c.replies.is_empty();
                        if has_replies_btn {
                            let rep_lbl = if c.replies_loading {
                                "Loading replies...".to_string()
                            } else {
                                let arrow = if c.replies_expanded { "▴" } else { "▾" };
                                let txt = c.reply_count.clone().unwrap_or_else(|| {
                                    if c.replies.len() == 1 {
                                        "1 reply".to_string()
                                    } else {
                                        format!("{} replies", c.replies.len())
                                    }
                                });
                                format!("{arrow}  {txt}")
                            };
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(rep_lbl).size(13.0).strong().color(Color32::from_rgb(62, 166, 255)))
                                        .fill(Color32::TRANSPARENT)
                                        .corner_radius(CornerRadius::same(16)),
                                )
                                .clicked()
                            {
                                intents.push(UiIntent::ToggleCommentReplies(idx));
                            }
                            if c.replies_expanded {
                                for rep in &c.replies {
                                    ui.add_space(6.0);
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = 10.0;
                                        let rav = v.images.get_or_load_row(None, rep.author_avatar_url.as_deref());
                                        let _ = draw_avatar_circle(ui, rav.as_ref(), 24.0, &rep.author);
                                        ui.vertical(|ui| {
                                            ui.set_max_width((width - 104.0).max(160.0));
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(&rep.author).size(12.5).strong().color(TEXT_PRIMARY));
                                                if !rep.published_text.is_empty() {
                                                    ui.label(RichText::new(&rep.published_text).size(11.5).color(TEXT_SECONDARY));
                                                }
                                            });
                                            ui.add(egui::Label::new(RichText::new(&rep.text).size(13.0).color(TEXT_PRIMARY)).wrap());
                                        });
                                    });
                                }
                            }
                        }
                    });
                });
                ui.add_space(16.0);
            }
        }
    }
}

/// Render Watch Description with clickable YouTube blue (`#3EA6FF`) timestamps (`1:23`, `1:02:15`)
/// that seek directly to that second, and clickable `#hashtags` that search YouTube!
fn render_rich_description(ui: &mut Ui, text: &str, intents: &mut Vec<UiIntent>) {
    for line in text.lines() {
        if line.trim().is_empty() {
            ui.add_space(6.0);
            continue;
        }
        let has_special = line.split_whitespace().any(|tok| {
            let cleaned = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | '.' | ';'));
            (cleaned.starts_with('#') && cleaned.len() > 1)
                || crate::model::parse_duration_text(cleaned).is_some()
        });
        if !has_special {
            ui.add(egui::Label::new(RichText::new(line).size(13.5).color(TEXT_PRIMARY)).wrap());
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
            for tok in line.split_whitespace() {
                let cleaned = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | '.' | ';'));
                if let Some(secs) = crate::model::parse_duration_text(cleaned) {
                    if ui
                        .add(
                            egui::Label::new(RichText::new(tok).size(13.5).color(GREEN_OK))
                                .sense(Sense::click()),
                        )
                        .clicked()
                    {
                        intents.push(UiIntent::SeekTo(secs as f64));
                    }
                } else if cleaned.starts_with('#') && cleaned.len() > 1 {
                    if ui
                        .add(
                            egui::Label::new(RichText::new(tok).size(13.5).color(GREEN_OK))
                                .sense(Sense::click()),
                        )
                        .clicked()
                    {
                        intents.push(UiIntent::RunSearch {
                            query: cleaned.to_string(),
                            filter: SearchFilter::All,
                        });
                    }
                } else {
                    ui.label(RichText::new(tok).size(13.5).color(TEXT_PRIMARY));
                }
            }
        });
    }
}

fn render_watch_up_next(ui: &mut Ui, width: f32, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    // 0. Active Playlist Queue Card (1:1 desktop youtube.com/watch?v=...&list=...)
    if !v.active_playlist_queue.is_empty() {
        Frame::new()
            .fill(Color32::from_rgb(20, 20, 20))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(48, 48, 48)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width((width - 24.0).max(240.0));
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Playlist queue").size(15.5).strong().color(Color32::WHITE));
                        ui.label(
                            RichText::new(format!(
                                "{} / {} videos",
                                (v.active_playlist_index + 1).min(v.active_playlist_queue.len()),
                                v.active_playlist_queue.len()
                            ))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, 14.0, 28.0, TEXT_SECONDARY, Color32::WHITE, "Close queue").clicked() {
                            intents.push(UiIntent::ClearPlaylistQueue);
                        }
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .id_salt("yt_watch_playlist_queue")
                    .drag_to_scroll(false)
                    .min_scrolled_height(220.0)
                    .max_height(276.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let row_w = (width - 36.0).max(220.0);
                        for (qi, qitem) in v.active_playlist_queue.iter().enumerate() {
                            let is_cur = qi == v.active_playlist_index;
                            let row_fill = if is_cur { Color32::from_rgb(39, 39, 39) } else { Color32::TRANSPARENT };
                            Frame::new()
                                .fill(row_fill)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(6, 5))
                                .show(ui, |ui| {
                                    ui.allocate_ui_with_layout(
                                        vec2(row_w - 12.0, 56.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            ui.allocate_ui(vec2(18.0, 18.0), |ui| {
                                                if is_cur {
                                                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                                    paint_icon(ui.painter(), ir.center(), 10.0, Icon::Play, YT_RED);
                                                } else {
                                                    ui.label(RichText::new(format!("{}", qi + 1)).size(11.5).color(TEXT_SECONDARY));
                                                }
                                            });
                                            let tex = v.images.get_or_load_wide(None, qitem.thumbnail_url.as_deref());
                                            let tr = draw_thumb(ui, tex.as_ref(), vec2(96.0, 54.0), 6);
                                            if tr.clicked() {
                                                intents.push(UiIntent::JumpPlaylistQueue(qi));
                                            }
                                            let tw = (row_w - 144.0).max(110.0);
                                            ui.allocate_ui_with_layout(
                                                vec2(tw, 52.0),
                                                egui::Layout::top_down(egui::Align::LEFT),
                                                |ui| {
                                                    ui.set_max_width(tw);
                                                    ui.spacing_mut().item_spacing.y = 2.0;
                                                    let qt = clamp_two_lines(&qitem.title, 44);
                                                    if ui
                                                        .add(egui::Label::new(RichText::new(qt).size(12.5).strong().color(TEXT_PRIMARY)).wrap().sense(Sense::click()))
                                                        .clicked()
                                                    {
                                                        intents.push(UiIntent::JumpPlaylistQueue(qi));
                                                    }
                                                    ui.add(egui::Label::new(RichText::new(&qitem.channel_name).size(11.0).color(TEXT_SECONDARY)).truncate());
                                                },
                                            );
                                        },
                                    );
                                });
                            ui.add_space(4.0);
                        }
                    });
            });
        ui.add_space(14.0);
    }

    // 1:1 Watch Page Live Chat Card above Related Videos whenever watching a Live Stream!
    if let Some(wd) = v.watch_data {
        if wd.live_chat_continuation.is_some() || wd.video.is_live || !v.watch_live_chat.is_empty() {
            crate::ui::studio::render_live_chat_panel(
                ui,
                width,
                460.0,
                v.watch_live_chat,
                v.watch_live_chat_draft,
                v.settings.account_info.as_ref(),
                v.images,
                false,
                intents,
            );
            ui.add_space(16.0);
        }
    }

    let Some(wd) = v.watch_data else {
        if v.watch_loading {
            for i in 0..8 {
                let (r, _) = ui.allocate_exact_size(vec2(width, 94.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(8), skeleton_color(ui, i as f32));
                ui.add_space(8.0);
            }
        }
        return;
    };

    if !wd.related_chips.is_empty() {
        let horiz_intent = ui.input(|i| i.modifiers.shift || i.smooth_scroll_delta.x.abs() > 0.1);
        ScrollArea::horizontal()
            .id_salt("yt_rel_chips")
            .drag_to_scroll(false)
            .enable_scrolling(horiz_intent)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for ch in &wd.related_chips {
                        let is_sel = v
                            .selected_related_chip
                            .map(|s| s == ch.label)
                            .unwrap_or(ch.is_selected);
                        let btn = egui::Button::new(
                            RichText::new(&ch.label)
                                .size(12.5)
                                .color(if is_sel { Color32::BLACK } else { TEXT_PRIMARY }),
                        )
                        .fill(if is_sel { TEXT_PRIMARY } else { BG_CHIP })
                        .corner_radius(CornerRadius::same(8));
                        if ui.add(btn).clicked() {
                            intents.push(UiIntent::SelectRelatedChip(ch.label.clone()));
                        }
                    }
                });
            });
        ui.add_space(10.0);
    }

    let filter_from_ch = v
        .selected_related_chip
        .map(|s| s.starts_with("From "))
        .unwrap_or(false);
    let active_ch_name = wd.video.channel_name.as_str();
    let filtered_related: Vec<&VideoItem> = wd
        .related_videos
        .iter()
        .filter(|item| {
            if filter_from_ch {
                item.channel_name.eq_ignore_ascii_case(active_ch_name)
            } else {
                true
            }
        })
        .collect();
    let display_list: Vec<&VideoItem> = if filtered_related.is_empty() {
        wd.related_videos.iter().collect()
    } else {
        filtered_related
    };

    for item in display_list {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let tex = v.images.get_or_load_wide(None, item.thumbnail_url.as_deref());
            let resp = draw_thumb(ui, tex.as_ref(), vec2(168.0, 94.0), 8);
            let dur = item.duration_display();
            if !dur.is_empty() {
                let bw = (dur.len() as f32 * 6.5 + 10.0).max(32.0);
                let br = Rect::from_min_max(
                    pos2(resp.rect.right() - bw - 4.0, resp.rect.bottom() - 20.0),
                    pos2(resp.rect.right() - 4.0, resp.rect.bottom() - 4.0),
                );
                ui.painter().rect_filled(br, CornerRadius::same(4), if item.is_live { YT_RED } else { Color32::from_rgba_unmultiplied(0, 0, 0, 215) });
                ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, &dur, egui::FontId::proportional(10.5), Color32::WHITE);
            }
            if resp.clicked() {
                intents.push(UiIntent::OpenVideo(item.clone()));
            }

            let text_w = (width - 168.0 - 8.0 - 26.0).max(110.0);
            ui.allocate_ui_with_layout(
                vec2(text_w, 94.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_min_width(text_w);
                    ui.set_max_width(text_w);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let up_title = clamp_two_lines(&item.title, 48);
                    if ui
                        .add(egui::Label::new(RichText::new(up_title).size(13.5).strong().color(TEXT_PRIMARY)).wrap().sense(Sense::click()))
                        .clicked()
                    {
                        intents.push(UiIntent::OpenVideo(item.clone()));
                    }
                    if ui
                        .add(egui::Label::new(RichText::new(&item.channel_name).size(12.0).color(TEXT_SECONDARY)).truncate().sense(Sense::click()))
                        .clicked()
                    {
                        if let Some(ref cid) = item.channel_id {
                            intents.push(UiIntent::OpenChannel(cid.clone()));
                        }
                    }
                    let meta = item.meta_line();
                    if !meta.is_empty() {
                        ui.add(egui::Label::new(RichText::new(meta).size(11.5).color(TEXT_SECONDARY)).truncate());
                    }
                },
            );

            let mb = icon_button(ui, Icon::MoreVert, 14.0, 22.0, TEXT_SECONDARY, Color32::WHITE, "More actions");
            let pid = mb.id.with("upnext_menu");
            if mb.clicked() {
                ui.memory_mut(|m| m.toggle_popup(pid));
            }
            egui::popup_below_widget(ui, pid, &mb, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                Frame::new()
                    .fill(Color32::from_rgb(40, 40, 40))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(0, 6))
                    .show(ui, |ui| {
                        ui.set_min_width(188.0);
                        if yt_popup_menu_row(ui, Icon::WatchLater, "Save to Watch later") {
                            intents.push(UiIntent::ToggleWatchLater(item.clone()));
                        }
                        if yt_popup_menu_row(ui, Icon::Downloads, "Download") {
                            intents.push(UiIntent::DownloadVideo(item.clone()));
                        }
                        if let Some(ref cid) = item.channel_id {
                            if yt_popup_menu_row(ui, Icon::Account, "Go to channel") {
                                intents.push(UiIntent::OpenChannel(cid.clone()));
                            }
                        }
                        if yt_popup_menu_row(ui, Icon::Share, "Share") {
                            intents.push(UiIntent::OpenShareModal(item.clone()));
                        }
                    });
            });
        });
        ui.add_space(10.0);
    }
}

pub fn render_search(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    // Filter pills (`All`, `Shorts`, `Videos`, `Channels`, `Playlists`, `Live`, `4K`, `HDR`)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for f in [
            SearchFilter::All,
            SearchFilter::Shorts,
            SearchFilter::Videos,
            SearchFilter::Channels,
            SearchFilter::Playlists,
            SearchFilter::Live,
            SearchFilter::Uhd4k,
            SearchFilter::Hdr,
        ] {
            let sel = *v.search_filter == f;
            let btn = egui::Button::new(
                RichText::new(f.label())
                    .size(13.0)
                    .strong()
                    .color(if sel { Color32::from_rgb(15, 15, 15) } else { TEXT_PRIMARY }),
            )
            .fill(if sel { TEXT_PRIMARY } else { BG_CHIP })
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 32.0));
            if ui.add(btn).clicked() {
                *v.search_filter = f;
                if !v.search_query.trim().is_empty() {
                    intents.push(UiIntent::RunSearch {
                        query: v.search_query.to_string(),
                        filter: f,
                    });
                }
            }
        }
    });
    ui.add_space(14.0);

    let search_scroll_key = v.search_query;
    let sr_out = ScrollArea::vertical()
        .id_salt(("yt_search_scroll", search_scroll_key))
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if v.search_loading {
                render_skeleton_grid(ui);
                return;
            }
            let Some(res) = v.search_results else {
                ui.label(RichText::new("Search YouTube videos, channels, 4K & HDR content...").size(15.0).color(TEXT_SECONDARY));
                return;
            };

            let avail_w = (ui.available_width() - 14.0).max(500.0);

            let thumb_w = (avail_w * 0.38).clamp(280.0, 440.0).round();
            let thumb_h = (thumb_w * 9.0 / 16.0).round();

            for ch in &res.channels {
                ui.allocate_ui_with_layout(
                    vec2(avail_w, 128.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 18.0;
                        // Centered circular 116px channel avatar inside the exact left thumb_w column (1:1 youtube.com/results!)
                        ui.allocate_ui_with_layout(
                            vec2(thumb_w, 120.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let pad = ((thumb_w - 116.0) * 0.5).max(0.0);
                                ui.add_space(pad);
                                let av = v.images.get_or_load(None, ch.avatar_url.as_deref());
                                if draw_avatar_circle(ui, av.as_ref(), 116.0, &ch.name).clicked() {
                                    intents.push(UiIntent::OpenChannel(ch.channel_id.clone()));
                                }
                            },
                        );
                        let meta_w = (avail_w - thumb_w - 140.0).max(200.0);
                        ui.allocate_ui_with_layout(
                            vec2(meta_w, 110.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ui.set_min_width(meta_w);
                                ui.set_max_width(meta_w);
                                ui.spacing_mut().item_spacing.y = 5.0;
                                if ui
                                    .add(egui::Label::new(RichText::new(&ch.name).size(18.5).strong().color(TEXT_PRIMARY)).sense(Sense::click()))
                                    .clicked()
                                {
                                    intents.push(UiIntent::OpenChannel(ch.channel_id.clone()));
                                }
                                if let Some(ref sc) = ch.subscriber_count {
                                    ui.label(RichText::new(sc).size(12.5).color(TEXT_SECONDARY));
                                } else {
                                    ui.label(RichText::new("Channel").size(12.5).color(TEXT_SECONDARY));
                                }
                                if let Some(ref desc) = ch.description {
                                    ui.add(egui::Label::new(RichText::new(desc).size(12.5).color(TEXT_SECONDARY)).wrap());
                                }
                            },
                        );
                        let sub_btn = egui::Button::new(
                            RichText::new("Subscribe")
                                .size(13.5)
                                .strong()
                                .color(Color32::from_rgb(15, 15, 15)),
                        )
                        .fill(TEXT_PRIMARY)
                        .corner_radius(CornerRadius::same(18))
                        .min_size(vec2(96.0, 36.0));
                        if ui.add(sub_btn).clicked() {
                            intents.push(UiIntent::ToggleSubscribe {
                                channel_id: ch.channel_id.clone(),
                                subscribe: true,
                            });
                        }
                    },
                );
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(14.0);
            }

            // If Shorts filter is active OR Shorts were returned alongside videos, render authentic 2:3 Shorts shelf!
            let show_shorts_top = *v.search_filter == SearchFilter::Shorts && !res.shorts.is_empty();
            if show_shorts_top {
                let mut off = 0usize;
                render_home_shorts_shelf(ui, avail_w, &res.shorts, &mut off, v.images, intents);
            }

            for (vi, item) in res.videos.iter().enumerate() {
                // Insert Shorts shelf cleanly after first 2 horizontal results just like desktop youtube.com/results!
                if vi == 2 && !show_shorts_top && !res.shorts.is_empty() {
                    let mut off = 0usize;
                    render_home_shorts_shelf(ui, avail_w, &res.shorts, &mut off, v.images, intents);
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    let tex = v.images.get_or_load_wide(None, item.thumbnail_url.as_deref());
                    let resp = draw_thumb(ui, tex.as_ref(), vec2(thumb_w, thumb_h), 12);
                    let dur = item.duration_display();
                    if !dur.is_empty() {
                        let bw = (dur.len() as f32 * 6.8 + 12.0).max(36.0);
                        let br = Rect::from_min_max(
                            pos2(resp.rect.right() - bw - 8.0, resp.rect.bottom() - 24.0),
                            pos2(resp.rect.right() - 8.0, resp.rect.bottom() - 6.0),
                        );
                        ui.painter().rect_filled(br, CornerRadius::same(4), if item.is_live { YT_RED } else { Color32::from_rgba_unmultiplied(0, 0, 0, 215) });
                        ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, &dur, egui::FontId::proportional(11.5), Color32::WHITE);
                    }
                    if resp.hovered() {
                        intents.push(UiIntent::PrefetchVideo(item.video_id.clone()));
                    }
                    if resp.clicked() {
                        intents.push(UiIntent::OpenVideo(item.clone()));
                    }

                    let meta_w = (avail_w - thumb_w - 18.0 - 28.0).max(200.0);
                    ui.allocate_ui_with_layout(
                        vec2(meta_w, thumb_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_min_width(meta_w);
                            ui.set_max_width(meta_w);
                            ui.spacing_mut().item_spacing.y = 6.0;
                            if ui
                                .add(egui::Label::new(RichText::new(&item.title).size(18.0).strong().color(TEXT_PRIMARY)).wrap().sense(Sense::click()))
                                .clicked()
                            {
                                intents.push(UiIntent::OpenVideo(item.clone()));
                            }
                            let meta = item.meta_line();
                            if !meta.is_empty() {
                                ui.label(RichText::new(meta).size(12.5).color(TEXT_SECONDARY));
                            }
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                let av = v.images.get_or_load_row(None, item.channel_avatar_url.as_deref());
                                if draw_avatar_circle(ui, av.as_ref(), 24.0, &item.channel_name).clicked() {
                                    if let Some(ref cid) = item.channel_id {
                                        intents.push(UiIntent::OpenChannel(cid.clone()));
                                    }
                                }
                                if ui
                                    .add(egui::Label::new(RichText::new(&item.channel_name).size(12.5).color(TEXT_SECONDARY)).sense(Sense::click()))
                                    .clicked()
                                {
                                    if let Some(ref cid) = item.channel_id {
                                        intents.push(UiIntent::OpenChannel(cid.clone()));
                                    }
                                }
                            });
                            if let Some(ref snip) = item.description_snippet {
                                ui.add(egui::Label::new(RichText::new(snip).size(12.5).color(TEXT_SECONDARY)).wrap());
                            }
                            if !item.badges.is_empty() {
                                ui.horizontal(|ui| {
                                    for b in &item.badges {
                                        Frame::new()
                                            .fill(BG_CHIP)
                                            .corner_radius(CornerRadius::same(4))
                                            .inner_margin(Margin::symmetric(6, 2))
                                            .show(ui, |ui| {
                                                ui.label(RichText::new(b).size(11.0).strong().color(TEXT_SECONDARY));
                                            });
                                    }
                                });
                            }
                        },
                    );

                    let mb = icon_button(ui, Icon::MoreVert, 15.0, 24.0, TEXT_SECONDARY, Color32::WHITE, "More actions");
                    let pid = mb.id.with("sr_menu");
                    if mb.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(pid));
                    }
                    egui::popup_below_widget(ui, pid, &mb, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                        Frame::new()
                            .fill(Color32::from_rgb(40, 40, 40))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(0, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(188.0);
                                if yt_popup_menu_row(ui, Icon::WatchLater, "Save to Watch later") {
                                    intents.push(UiIntent::ToggleWatchLater(item.clone()));
                                }
                                if yt_popup_menu_row(ui, Icon::Downloads, "Download") {
                                    intents.push(UiIntent::DownloadVideo(item.clone()));
                                }
                                if let Some(ref cid) = item.channel_id {
                                    if yt_popup_menu_row(ui, Icon::Account, "Go to channel") {
                                        intents.push(UiIntent::OpenChannel(cid.clone()));
                                    }
                                }
                                if yt_popup_menu_row(ui, Icon::Share, "Share") {
                                    intents.push(UiIntent::OpenShareModal(item.clone()));
                                }
                            });
                    });
                });
                ui.add_space(16.0);
            }
            if res.videos.len() <= 2 && !show_shorts_top && !res.shorts.is_empty() {
                let mut off = 0usize;
                render_home_shorts_shelf(ui, avail_w, &res.shorts, &mut off, v.images, intents);
            }
            if v.search_loading_more {
                ui.add_space(8.0);
                ui.label(RichText::new("Loading more results...").size(13.0).color(TEXT_SECONDARY));
                ui.add_space(16.0);
            }
        });

    let has_more = v
        .search_results
        .and_then(|r| r.continuation.as_ref())
        .is_some();
    if has_more
        && !v.search_loading
        && !v.search_loading_more
        && sr_out.state.offset.y + sr_out.inner_rect.height() >= (sr_out.content_size.y - 420.0).max(0.0)
    {
        intents.push(UiIntent::LoadMoreSearch);
    }
}

pub fn render_shorts(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    let list = if !v.home_shorts.is_empty() {
        v.home_shorts
    } else {
        v.feed_videos
    };

    if v.shorts_loading && list.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            let h = (ui.available_height() - 48.0).clamp(440.0, 720.0);
            let w = (h * 9.0 / 16.0).round();
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(14), skeleton_color(ui, 0.0));
            ui.add_space(12.0);
            ui.label(RichText::new("Loading Shorts...").size(13.5).color(TEXT_SECONDARY));
        });
        return;
    }

    if list.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(120.0);
            ui.label(RichText::new("Could not load Shorts right now.").size(15.0).color(TEXT_SECONDARY));
            ui.add_space(12.0);
            if yt_pill_btn(ui, "Retry loading Shorts").clicked() {
                intents.push(UiIntent::LoadShortsFeed);
            }
        });
        return;
    }

    // Mouse-wheel & smooth touchpad scroll up/down steps cleanly between Shorts!
    let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
    if !*v.shorts_comments_open {
        if scroll_y.abs() > 0.5 {
            *v.shorts_scroll_accum += scroll_y;
            if *v.shorts_scroll_accum <= -26.0 {
                *v.shorts_scroll_accum = 0.0;
                intents.push(UiIntent::ShortsStep(1));
            } else if *v.shorts_scroll_accum >= 26.0 {
                *v.shorts_scroll_accum = 0.0;
                intents.push(UiIntent::ShortsStep(-1));
            }
        } else {
            // Decay gently between scroll gestures
            *v.shorts_scroll_accum *= 0.80;
            if v.shorts_scroll_accum.abs() < 0.5 {
                *v.shorts_scroll_accum = 0.0;
            }
        }
    }

    let idx = v.shorts_index.min(list.len().saturating_sub(1));
    let item = &list[idx];
    let matching_watch = v
        .watch_data
        .filter(|w| w.video.video_id == item.video_id);
    let is_liked = v
        .current_video
        .filter(|c| c.video_id == item.video_id)
        .and_then(|c| c.is_liked)
        .unwrap_or(false);
    let is_disliked = v
        .current_video
        .filter(|c| c.video_id == item.video_id)
        .and_then(|c| c.is_disliked)
        .unwrap_or(false);
    let like_label = matching_watch
        .and_then(|w| w.like_count_text.as_deref())
        .unwrap_or("Like");
    let comment_label = matching_watch
        .and_then(|w| w.comment_count_text.as_deref())
        .map(|s| s.replace(" Comments", "").replace(" Comment", ""))
        .unwrap_or_else(|| "Comments".to_string());
    let channel_name = matching_watch
        .map(|w| w.video.channel_name.as_str())
        .filter(|s| !s.is_empty() && *s != "Shorts")
        .unwrap_or(if item.channel_name.is_empty() { "YouTube" } else { &item.channel_name });
    let channel_id = matching_watch
        .and_then(|w| w.video.channel_id.clone())
        .or_else(|| item.channel_id.clone());
    let channel_av = matching_watch
        .and_then(|w| w.video.channel_avatar_url.as_deref())
        .or(item.channel_avatar_url.as_deref());
    let is_subscribed = matching_watch.map(|w| w.is_subscribed).unwrap_or(false);

    let avail_w = ui.available_width();
    // Prefetch next 2 Shorts' portrait thumbnails so every slide animation is instant & crisp!
    for ahead in 1..=2 {
        if let Some(next_s) = list.get(idx + ahead) {
            let _ = v.images.get_or_load_portrait(None, next_s.thumbnail_url.as_deref());
        }
    }

    let avail_h = ui.available_height();
    // Full-height desktop youtube.com/shorts scale (fills ~97% of viewport height — never tiny!)
    let h = (avail_h - 14.0).clamp(440.0, 1400.0);
    let w = (h * 9.0 / 16.0).round().min((avail_w - 170.0).max(260.0));
    let drawer_w = if *v.shorts_comments_open && avail_w > w + 380.0 {
        360.0_f32.min((avail_w - w - 110.0).max(280.0))
    } else {
        0.0
    };

    // Silky 260ms cubic ease-out vertical slide transition offset
    let anim_p = v.shorts_slide_progress.clamp(0.0, 1.0);
    let is_animating = anim_p < 0.999;
    let eased = 1.0 - (1.0 - anim_p).powi(3);
    let slide_span = h + 28.0;
    let incoming_dy = if is_animating {
        (v.shorts_slide_dir as f32) * (1.0 - eased) * slide_span
    } else {
        0.0
    };
    let outgoing_dy = if is_animating {
        -(v.shorts_slide_dir as f32) * eased * slide_span
    } else {
        0.0
    };
    if is_animating {
        ui.ctx().request_repaint();
    }

    let viewport_rect = ui.available_rect_before_wrap();
    let mut clipped_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(viewport_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    clipped_ui.set_clip_rect(viewport_rect);

    let group_w = w + 14.0 + 64.0 + if drawer_w > 0.0 { drawer_w + 16.0 } else { 0.0 };
    let pad = ((avail_w - group_w - 72.0) * 0.5).max(8.0);
    let base_x = viewport_rect.left() + pad;
    let base_y = viewport_rect.top() + ((avail_h - h) * 0.5).max(4.0);

    // Paint outgoing Short sliding smoothly out of frame during vertical scroll transition!
    if is_animating {
        let out_rect = Rect::from_min_size(pos2(base_x, base_y + outgoing_dy), vec2(w, h));
        clipped_ui
            .painter()
            .rect_filled(out_rect, CornerRadius::same(12), Color32::BLACK);
        if let Some(prev_tex) = v.images.get_or_load_portrait(None, v.shorts_prev_thumb_url) {
            egui::Image::new((prev_tex.id(), out_rect.size()))
                .corner_radius(CornerRadius::same(12))
                .paint_at(&clipped_ui, out_rect);
        }
    }

    // Incoming (active) Short + Right Action Stack + Comments Drawer positioned at animated Y
    let active_row_rect = Rect::from_min_size(
        pos2(base_x, base_y + incoming_dy),
        vec2(group_w + 20.0, h),
    );
    let mut row_ui = clipped_ui.new_child(
        egui::UiBuilder::new()
            .max_rect(active_row_rect)
            .layout(egui::Layout::left_to_right(egui::Align::TOP)),
    );
    row_ui.set_clip_rect(viewport_rect);

    // Dedicated 1:1 Desktop 9:16 Vertical Shorts Player
    render_shorts_player_box(
        &mut row_ui,
        vec2(w, h),
        item,
        channel_name,
        channel_id.as_deref(),
        channel_av,
        is_subscribed,
        v,
        intents,
    );

    // Right-side vertical Shorts action stack — bottom FLUSH with player bottom (exact youtube.com/shorts!)
    let in_wl = v
        .settings
        .watch_later
        .iter()
        .any(|x| x.video_id == item.video_id);
    row_ui.add_space(14.0);
    row_ui.allocate_ui_with_layout(
        vec2(64.0, h),
        egui::Layout::bottom_up(egui::Align::Center),
        |ui| {
            ui.set_min_width(64.0);
            ui.set_max_width(64.0);
            // Bottom: 40x40 rounded-8 creator/sound thumbnail (exact youtube.com/shorts!)
            let sound_tex = v
                .images
                .get_or_load_row(None, channel_av.or(item.thumbnail_url.as_deref()));
            if draw_thumb(ui, sound_tex.as_ref(), vec2(40.0, 40.0), 8).clicked() {
                if let Some(ref cid) = channel_id {
                    intents.push(UiIntent::OpenChannel(cid.clone()));
                }
            }
            ui.add_space(12.0);
            if shorts_action_circle(ui, Icon::Pip, "", v.pip_open)
                .on_hover_text("Picture-in-Picture (Alt+P)")
                .clicked()
            {
                intents.push(UiIntent::TogglePip);
            }
            ui.add_space(8.0);
            if shorts_action_circle(ui, Icon::Share, "Share", false).clicked() {
                intents.push(UiIntent::OpenShareModal(item.clone()));
            }
            ui.add_space(8.0);
            if shorts_action_circle(
                ui,
                if in_wl { Icon::Check } else { Icon::Bookmark },
                if in_wl { "Saved" } else { "Save" },
                in_wl,
            )
            .clicked()
            {
                intents.push(UiIntent::ToggleWatchLater(item.clone()));
            }
            ui.add_space(8.0);
            if shorts_action_circle(
                ui,
                Icon::Comment,
                &comment_label,
                *v.shorts_comments_open,
            )
            .clicked()
            {
                *v.shorts_comments_open = !*v.shorts_comments_open;
            }
            ui.add_space(8.0);
            if shorts_action_circle(
                ui,
                if is_disliked { Icon::ThumbDownFilled } else { Icon::ThumbDown },
                "Dislike",
                is_disliked,
            )
            .clicked()
            {
                intents.push(UiIntent::ToggleDislike(item.clone()));
            }
            ui.add_space(8.0);
            if shorts_action_circle(
                ui,
                if is_liked { Icon::ThumbUpFilled } else { Icon::ThumbUp },
                like_label,
                is_liked,
            )
            .clicked()
            {
                intents.push(UiIntent::ToggleLike(item.clone()));
            }
        },
    );

    // Optional full-height slide-out Comments panel beside the Short (exact youtube.com/shorts UX!)
    if drawer_w > 0.0 {
        row_ui.add_space(16.0);
        Frame::new()
            .fill(Color32::from_rgb(24, 24, 24))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(46, 46, 46)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(14))
            .show(&mut row_ui, |ui| {
                ui.set_min_size(vec2(drawer_w - 28.0, h - 28.0));
                ui.set_max_size(vec2(drawer_w - 28.0, h - 28.0));
                ui.allocate_ui_with_layout(
                    vec2(drawer_w - 28.0, h - 28.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_min_width(drawer_w - 28.0);
                        let hdr_count = matching_watch
                            .and_then(|w| w.comment_count_text.as_deref())
                            .map(|s| s.replace(" Comments", "").replace(" Comment", ""))
                            .unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Comments").size(16.5).strong().color(TEXT_PRIMARY));
                            if !hdr_count.is_empty() {
                                ui.label(RichText::new(&hdr_count).size(14.0).color(TEXT_SECONDARY));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, Icon::Close, 15.0, 28.0, TEXT_SECONDARY, Color32::WHITE, "Close comments").clicked() {
                                    *v.shorts_comments_open = false;
                                }
                            });
                        });
                        ui.separator();
                        ui.add_space(4.0);
                        let composer_h = if *v.comment_focused || !v.comment_draft.is_empty() { 96.0 } else { 52.0 };
                        let list_h = (h - 28.0 - 44.0 - composer_h).max(120.0);
                        ScrollArea::vertical()
                            .id_salt(("shorts_comments", &item.video_id))
                            .drag_to_scroll(false)
                            .max_height(list_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if let Some(wd) = matching_watch {
                                    if wd.comments.is_empty() {
                                        ui.label(RichText::new("No comments yet. Be the first to comment!").size(13.0).color(TEXT_SECONDARY));
                                    } else {
                                        for (cidx, c) in wd.comments.iter().take(40).enumerate() {
                                            ui.horizontal_top(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                let av = v.images.get_or_load_row(None, c.author_avatar_url.as_deref());
                                                let _ = draw_avatar_circle(ui, av.as_ref(), 30.0, &c.author);
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 3.0;
                                                    ui.set_max_width(drawer_w - 86.0);
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new(&c.author).size(12.0).strong().color(TEXT_PRIMARY));
                                                        if !c.published_text.is_empty() {
                                                            ui.label(RichText::new(&c.published_text).size(11.0).color(TEXT_SECONDARY));
                                                        }
                                                    });
                                                    ui.add(egui::Label::new(RichText::new(&c.text).size(12.5).color(TEXT_PRIMARY)).wrap());
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 6.0;
                                                        let (lr, lresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                                                        if lresp.hovered() {
                                                            ui.painter().circle_filled(lr.center(), 12.0, BG_CHIP);
                                                        }
                                                        paint_icon(
                                                            ui.painter(),
                                                            lr.center(),
                                                            12.5,
                                                            if c.is_liked { Icon::ThumbUpFilled } else { Icon::ThumbUp },
                                                            if c.is_liked { Color32::WHITE } else { TEXT_PRIMARY },
                                                        );
                                                        if lresp.clicked() {
                                                            intents.push(UiIntent::ToggleCommentLike { comment_idx: cidx, is_like: true });
                                                        }
                                                        if !c.like_count.is_empty() {
                                                            ui.label(RichText::new(&c.like_count).size(11.0).color(TEXT_SECONDARY));
                                                        }
                                                        let (dr, dresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                                                        if dresp.hovered() {
                                                            ui.painter().circle_filled(dr.center(), 12.0, BG_CHIP);
                                                        }
                                                        paint_icon(
                                                            ui.painter(),
                                                            dr.center(),
                                                            12.5,
                                                            if c.is_disliked { Icon::ThumbDownFilled } else { Icon::ThumbDown },
                                                            if c.is_disliked { Color32::WHITE } else { TEXT_PRIMARY },
                                                        );
                                                        if dresp.clicked() {
                                                            intents.push(UiIntent::ToggleCommentLike { comment_idx: cidx, is_like: false });
                                                        }
                                                        if ui
                                                            .add(
                                                                egui::Button::new(RichText::new("Reply").size(11.5).strong().color(TEXT_PRIMARY))
                                                                    .fill(Color32::TRANSPARENT)
                                                                    .corner_radius(CornerRadius::same(12))
                                                                    .min_size(vec2(44.0, 24.0)),
                                                            )
                                                            .clicked()
                                                        {
                                                            if *v.reply_target_idx == Some(cidx) {
                                                                *v.reply_target_idx = None;
                                                                v.reply_draft.clear();
                                                            } else {
                                                                *v.reply_target_idx = Some(cidx);
                                                                v.reply_draft.clear();
                                                            }
                                                        }
                                                    });

                                                    // Inline Reply Box inside Shorts comments drawer
                                                    if *v.reply_target_idx == Some(cidx) {
                                                        ui.add_space(4.0);
                                                        let rw = (drawer_w - 96.0).max(140.0);
                                                        let rresp = ui.add(
                                                            egui::TextEdit::singleline(v.reply_draft)
                                                                .frame(false)
                                                                .desired_width(rw)
                                                                .hint_text("Add a reply..."),
                                                        );
                                                        let ry = rresp.rect.bottom() + 2.0;
                                                        ui.painter().line_segment(
                                                            [pos2(rresp.rect.left(), ry), pos2(rresp.rect.left() + rw, ry)],
                                                            Stroke::new(1.2_f32, Color32::from_rgb(200, 200, 200)),
                                                        );
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            let can_rep = !v.reply_draft.trim().is_empty();
                                                            let enter_rep = rresp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                                            if ui.small_button("Cancel").clicked() {
                                                                *v.reply_target_idx = None;
                                                                v.reply_draft.clear();
                                                            }
                                                            let rb = egui::Button::new(
                                                                RichText::new("Reply")
                                                                    .size(11.5)
                                                                    .strong()
                                                                    .color(if can_rep { Color32::from_rgb(15, 15, 15) } else { TEXT_MUTED }),
                                                            )
                                                            .fill(if can_rep { Color32::from_rgb(62, 166, 255) } else { BG_CHIP })
                                                            .corner_radius(CornerRadius::same(14));
                                                            if ui.add_enabled(can_rep, rb).clicked() || (enter_rep && can_rep) {
                                                                let rtxt = v.reply_draft.trim().to_string();
                                                                v.reply_draft.clear();
                                                                *v.reply_target_idx = None;
                                                                intents.push(UiIntent::PostCommentReply {
                                                                    comment_idx: cidx,
                                                                    text: rtxt,
                                                                });
                                                            }
                                                        });
                                                    }

                                                    // Expandable replies toggle & list
                                                    if c.reply_count.is_some() || !c.replies.is_empty() {
                                                        let arrow = if c.replies_expanded { "▴" } else { "▾" };
                                                        let rlbl = if c.replies_loading {
                                                            "Loading replies...".to_string()
                                                        } else {
                                                            format!(
                                                                "{arrow} {}",
                                                                c.reply_count.clone().unwrap_or_else(|| format!("{} replies", c.replies.len()))
                                                            )
                                                        };
                                                        if ui
                                                            .add(
                                                                egui::Button::new(RichText::new(rlbl).size(12.0).strong().color(Color32::from_rgb(62, 166, 255)))
                                                                    .fill(Color32::TRANSPARENT),
                                                            )
                                                            .clicked()
                                                        {
                                                            intents.push(UiIntent::ToggleCommentReplies(cidx));
                                                        }
                                                        if c.replies_expanded {
                                                            for rep in &c.replies {
                                                                ui.horizontal_top(|ui| {
                                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                                    let rav = v.images.get_or_load_row(None, rep.author_avatar_url.as_deref());
                                                                    let _ = draw_avatar_circle(ui, rav.as_ref(), 20.0, &rep.author);
                                                                    ui.vertical(|ui| {
                                                                        ui.set_max_width((drawer_w - 116.0).max(120.0));
                                                                        ui.label(RichText::new(&rep.author).size(11.5).strong().color(TEXT_PRIMARY));
                                                                        ui.add(egui::Label::new(RichText::new(&rep.text).size(12.0).color(TEXT_PRIMARY)).wrap());
                                                                    });
                                                                });
                                                                ui.add_space(4.0);
                                                            }
                                                        }
                                                    }
                                                });
                                            });
                                            ui.add_space(12.0);
                                        }
                                    }
                                } else {
                                    ui.label(RichText::new("Loading comments...").size(13.0).color(TEXT_SECONDARY));
                                }
                            });

                        // Bottom-docked 1:1 YouTube Shorts "Add a comment..." Composer!
                        ui.separator();
                        ui.add_space(6.0);
                        let acct = v.settings.account_info.as_ref();
                        let my_av = acct
                            .and_then(|a| a.avatar_url.as_deref())
                            .and_then(|u| v.images.get_or_load_row(None, Some(u)));
                        let my_name = acct.map(|a| a.name.as_str()).unwrap_or("You");
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let _ = draw_avatar_circle(ui, my_av.as_ref(), 28.0, my_name);
                            ui.vertical(|ui| {
                                let iw = (drawer_w - 72.0).max(160.0);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(v.comment_draft)
                                        .frame(false)
                                        .desired_width(iw)
                                        .hint_text("Add a comment..."),
                                );
                                if resp.gained_focus() || resp.has_focus() {
                                    *v.comment_focused = true;
                                }
                                let ly = resp.rect.bottom() + 3.0;
                                ui.painter().line_segment(
                                    [pos2(resp.rect.left(), ly), pos2(resp.rect.left() + iw, ly)],
                                    Stroke::new(
                                        if resp.has_focus() { 2.0_f32 } else { 1.0_f32 },
                                        if resp.has_focus() { Color32::from_rgb(241, 241, 241) } else { Color32::from_rgb(63, 63, 63) },
                                    ),
                                );
                                let enter_post = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if *v.comment_focused || !v.comment_draft.is_empty() {
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        for em in ["😀", "🔥", "❤️", "😂", "👍"] {
                                            if ui
                                                .add(egui::Button::new(RichText::new(em).size(13.0)).fill(Color32::TRANSPARENT).min_size(vec2(22.0, 22.0)))
                                                .clicked()
                                            {
                                                v.comment_draft.push_str(em);
                                            }
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let can_post = !v.comment_draft.trim().is_empty();
                                            let pbtn = egui::Button::new(
                                                RichText::new("Comment")
                                                    .size(12.0)
                                                    .strong()
                                                    .color(if can_post { Color32::from_rgb(15, 15, 15) } else { TEXT_MUTED }),
                                            )
                                            .fill(if can_post { Color32::from_rgb(62, 166, 255) } else { BG_CHIP })
                                            .corner_radius(CornerRadius::same(16))
                                            .min_size(vec2(76.0, 28.0));
                                            if ui.add_enabled(can_post, pbtn).clicked() || (enter_post && can_post) {
                                                let txt = v.comment_draft.trim().to_string();
                                                v.comment_draft.clear();
                                                *v.comment_focused = false;
                                                intents.push(UiIntent::PostComment(txt));
                                            }
                                            if ui
                                                .add(egui::Button::new(RichText::new("Cancel").size(12.0).color(TEXT_PRIMARY)).fill(Color32::TRANSPARENT))
                                                .clicked()
                                            {
                                                v.comment_draft.clear();
                                                *v.comment_focused = false;
                                            }
                                        });
                                    });
                                }
                            });
                        });
                    },
                );
            });
    }

    // Rock-steady far-right Up / Down 56px circular navigation arrows (exact youtube.com/shorts, zero extra counter!)
    let nav_r = Rect::from_min_size(
        pos2(viewport_rect.right() - 68.0, viewport_rect.center().y - 64.0),
        vec2(64.0, 136.0),
    );
    let mut nav_ui = clipped_ui.new_child(
        egui::UiBuilder::new()
            .max_rect(nav_r)
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    if idx > 0 {
        if shorts_nav_circle(&mut nav_ui, Icon::ArrowUp, "Previous Short (↑)").clicked() {
            intents.push(UiIntent::ShortsStep(-1));
        }
        nav_ui.add_space(16.0);
    } else {
        nav_ui.add_space(72.0);
    }
    if shorts_nav_circle(&mut nav_ui, Icon::ArrowDown, "Next Short (↓)").clicked() {
        intents.push(UiIntent::ShortsStep(1));
    }
}

/// Dedicated 1:1 Desktop YouTube Shorts 9:16 Player (clean top controls + bottom creator/title + sleek red seek bar).
#[allow(clippy::too_many_arguments)]
fn render_shorts_player_box(
    ui: &mut Ui,
    size: Vec2,
    item: &VideoItem,
    channel_name: &str,
    channel_id: Option<&str>,
    channel_av: Option<&str>,
    is_subscribed: bool,
    v: &mut ViewCtx<'_>,
    intents: &mut Vec<UiIntent>,
) {
    let (vrect, vresp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(vrect, CornerRadius::same(12), Color32::BLACK);

    // 1. Rounded 12px portrait video frame or portrait poster
    if let Some(tex) = v.video_texture {
        let aspect = v
            .video_stats
            .filter(|s| s.src_width > 0 && s.src_height > 0)
            .map(|s| s.src_width as f32 / s.src_height as f32)
            .unwrap_or(9.0 / 16.0);
        let draw_r = if vrect.width() / vrect.height().max(1.0) > aspect {
            let h = vrect.height();
            Rect::from_center_size(vrect.center(), vec2(h * aspect, h))
        } else {
            let w = vrect.width();
            Rect::from_center_size(vrect.center(), vec2(w, w / aspect))
        };
        egui::Image::new((tex.id(), draw_r.size()))
            .corner_radius(CornerRadius::same(12))
            .paint_at(ui, draw_r);
    } else if let Some(poster) = v.images.get_or_load_portrait(None, item.thumbnail_url.as_deref()) {
        egui::Image::new((poster.id(), vrect.size()))
            .corner_radius(CornerRadius::same(12))
            .paint_at(ui, vrect);
    }

    if v.video_loading {
        let t = ui.ctx().input(|i| i.time);
        paint_youtube_spinner(p, vrect.center(), 22.0, t);
        ui.ctx().request_repaint();
    }

    // Reserve bottom seek hit zone so clicking the progress bar NEVER toggles Play/Pause!
    let bar_hit_r = Rect::from_min_max(
        pos2(vrect.left(), vrect.bottom() - 16.0),
        vrect.max,
    );
    let pointer_on_bar = ui
        .ctx()
        .input(|i| i.pointer.hover_pos().map(|pt| bar_hit_r.contains(pt)).unwrap_or(false));
    handle_hold_2x_and_click(
        ui,
        vrect,
        &vresp,
        !pointer_on_bar && !*v.player_menu_open,
        false,
        intents,
    );

    // Center subtle Play circle when paused
    if !v.is_playing && !v.video_loading {
        p.circle_filled(vrect.center(), 30.0, Color32::from_rgba_unmultiplied(0, 0, 0, 155));
        paint_icon(p, vrect.center(), 24.0, Icon::Play, Color32::WHITE);
    }

    // 2. Top hover control bar with smooth gradient scrim (no hard rectangular box!)
    let pointer_in = ui
        .ctx()
        .input(|i| i.pointer.hover_pos().map(|pt| vrect.contains(pt)).unwrap_or(false));
    if pointer_in || *v.player_menu_open || !v.is_playing {
        let top_r = Rect::from_min_size(vrect.min, vec2(vrect.width(), 74.0));
        paint_vertical_gradient_scrim(
            p,
            top_r,
            165,
            0,
            CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 },
        );
        let ty = vrect.top() + 26.0;

        // Play/Pause circle
        let pp_r = Rect::from_center_size(pos2(vrect.left() + 26.0, ty), Vec2::splat(34.0));
        let pp_resp = ui.interact(pp_r, ui.id().with("sh_pp"), Sense::click()).on_hover_text("Play/Pause (K)");
        p.circle_filled(pp_r.center(), 17.0, Color32::from_rgba_unmultiplied(0, 0, 0, if pp_resp.hovered() { 180 } else { 115 }));
        paint_icon(p, pp_r.center(), 15.0, if v.is_playing { Icon::Pause } else { Icon::Play }, Color32::WHITE);
        if pp_resp.clicked() { intents.push(UiIntent::TogglePlayPause); }

        // Mute circle + hover-expanding volume pill (never covers captions at top of Short!)
        let vol_r = Rect::from_center_size(pos2(vrect.left() + 70.0, ty), Vec2::splat(36.0));
        let vol_zone = Rect::from_min_size(pos2(vrect.left() + 50.0, ty - 20.0), vec2(112.0, 40.0));
        let hover_vol = ui
            .ctx()
            .input(|i| i.pointer.hover_pos().map(|pt| vol_zone.contains(pt)).unwrap_or(false));
        let vol_resp = ui.interact(vol_r, ui.id().with("sh_vol"), Sense::click()).on_hover_text("Mute (M)");
        p.circle_filled(vol_r.center(), 18.0, Color32::from_rgba_unmultiplied(0, 0, 0, if vol_resp.hovered() { 180 } else { 115 }));
        let vol_ic = if v.settings.muted || v.settings.volume <= 0.001 {
            Icon::VolumeMute
        } else if v.settings.volume < 0.5 {
            Icon::VolumeLow
        } else {
            Icon::VolumeHigh
        };
        paint_icon(p, vol_r.center(), 15.0, vol_ic, Color32::WHITE);
        if vol_resp.clicked() { intents.push(UiIntent::ToggleMute); }

        if hover_vol {
            let vsl_bg = Rect::from_min_size(pos2(vrect.left() + 92.0, ty - 14.0), vec2(68.0, 28.0));
            p.rect_filled(vsl_bg, CornerRadius::same(14), Color32::from_rgba_unmultiplied(0, 0, 0, 140));
            let vsl_r = Rect::from_min_size(pos2(vrect.left() + 100.0, ty - 8.0), vec2(52.0, 16.0));
            let vsl_resp = ui.interact(vsl_r, ui.id().with("sh_vsl"), Sense::click_and_drag());
            let cur_v = if v.settings.muted { 0.0 } else { v.settings.volume.clamp(0.0, 1.0) };
            p.rect_filled(Rect::from_min_max(pos2(vsl_r.left(), ty - 1.5), pos2(vsl_r.right(), ty + 1.5)), CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, 85));
            let vfx = vsl_r.left() + vsl_r.width() * cur_v;
            p.rect_filled(Rect::from_min_max(pos2(vsl_r.left(), ty - 1.5), pos2(vfx, ty + 1.5)), CornerRadius::same(2), Color32::WHITE);
            p.circle_filled(pos2(vfx, ty), 4.5, Color32::WHITE);
            if vsl_resp.clicked() || vsl_resp.dragged() {
                if let Some(pt) = vsl_resp.interact_pointer_pos() {
                    let nv = ((pt.x - vsl_r.left()) / vsl_r.width().max(1.0)).clamp(0.0, 1.0);
                    intents.push(UiIntent::SetVolume(nv));
                }
            }
        }

        // Top-right Settings gear (Quality + VSR Upscaling popup)
        let gear_r = Rect::from_center_size(pos2(vrect.right() - 26.0, ty), Vec2::splat(34.0));
        let gear_resp = ui.interact(gear_r, ui.id().with("sh_gear"), Sense::click()).on_hover_text("Quality & Upscaling");
        p.circle_filled(gear_r.center(), 17.0, Color32::from_rgba_unmultiplied(0, 0, 0, if gear_resp.hovered() || *v.player_menu_open { 190 } else { 115 }));
        paint_icon(p, gear_r.center(), 15.0, Icon::Settings, Color32::WHITE);
        if gear_resp.clicked() {
            *v.player_menu_open = !*v.player_menu_open;
            *v.player_menu_page = PlayerMenuPage::Quality;
        }

        // Live VSR / Upscaler pill right beside gear (if active)
        if let Some(st) = v.video_stats {
            if st.vsr_hardware_active || (st.upscale_label != "Off" && v.settings.upscale_mode.is_enabled()) {
                let lbl = if st.vsr_hardware_active { "RTX VSR" } else if st.upscale_label.contains("CAS") { "CAS" } else { "Lanczos" };
                let bw = (lbl.len() as f32 * 6.8 + 18.0).max(52.0);
                let br = Rect::from_center_size(pos2(gear_r.left() - bw * 0.5 - 6.0, ty), vec2(bw, 22.0));
                let col = if st.vsr_hardware_active { Color32::from_rgb(52, 211, 120) } else { Color32::from_rgb(80, 175, 255) };
                p.rect_filled(br, CornerRadius::same(11), Color32::from_rgba_unmultiplied(14, 42, 26, 210));
                p.rect_stroke(br, CornerRadius::same(11), Stroke::new(1.0_f32, col), egui::StrokeKind::Inside);
                p.text(br.center(), egui::Align2::CENTER_CENTER, lbl, egui::FontId::proportional(10.5), Color32::WHITE);
            }
        }

        if *v.player_menu_open {
            render_player_settings_popup(ui.ctx(), gear_r, gear_r, v, intents);
        }
    }

    // 3. Smooth multi-stop bottom gradient scrim + Channel Avatar + @handle + Subscribe + 2-line Title
    let bot_r = Rect::from_min_max(pos2(vrect.left(), vrect.bottom() - 154.0), vrect.max);
    paint_vertical_gradient_scrim(
        p,
        bot_r,
        0,
        215,
        CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 },
    );
    let info_r = Rect::from_min_max(
        pos2(vrect.left() + 14.0, vrect.bottom() - 100.0),
        pos2(vrect.right() - 14.0, vrect.bottom() - 16.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(info_r)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    child.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let av = v.images.get_or_load_row(None, channel_av);
        if draw_avatar_circle(ui, av.as_ref(), 32.0, channel_name).clicked() {
            if let Some(cid) = channel_id {
                intents.push(UiIntent::OpenChannel(cid.to_string()));
            }
        }
        let handle = format!("@{}", channel_name.trim_start_matches('@'));
        if ui
            .add(
                egui::Label::new(RichText::new(handle).size(13.5).strong().color(Color32::WHITE))
                    .truncate()
                    .sense(Sense::click()),
            )
            .clicked()
        {
            if let Some(cid) = channel_id {
                intents.push(UiIntent::OpenChannel(cid.to_string()));
            }
        }
        if let Some(cid) = channel_id {
            let sub_btn = egui::Button::new(
                RichText::new(if is_subscribed { "Subscribed" } else { "Subscribe" })
                    .size(12.0)
                    .strong()
                    .color(if is_subscribed { TEXT_PRIMARY } else { Color32::BLACK }),
            )
            .fill(if is_subscribed { BG_CHIP } else { Color32::WHITE })
            .corner_radius(CornerRadius::same(16))
            .min_size(vec2(72.0, 28.0));
            if ui.add(sub_btn).clicked() {
                intents.push(UiIntent::ToggleSubscribe {
                    channel_id: cid.to_string(),
                    subscribe: !is_subscribed,
                });
            }
        }
    });
    child.add_space(4.0);
    let short_title = clamp_two_lines(&item.title, 66);
    child.add(egui::Label::new(RichText::new(short_title).size(13.0).color(Color32::WHITE)).wrap());

    // 4. Authentic youtube.com/shorts progress bar flush along the very bottom edge
    if !v.video_loading {
        let seek_resp = ui
            .interact(bar_hit_r, ui.id().with("sh_seek"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        let active_bar = seek_resp.hovered() || seek_resp.dragged();
        let bh = if active_bar { 5.5 } else { 3.0 };
        let bar_left = vrect.left() + 2.0;
        let bar_right = vrect.right() - 2.0;
        let bar_w = (bar_right - bar_left).max(1.0);
        let bar_top = vrect.bottom() - bh;
        let bar_bot = vrect.bottom();

        p.rect_filled(
            Rect::from_min_max(pos2(bar_left, bar_top), pos2(bar_right, bar_bot)),
            CornerRadius { nw: 0, ne: 0, sw: 10, se: 10 },
            Color32::from_rgba_unmultiplied(255, 255, 255, if active_bar { 95 } else { 65 }),
        );
        let frac = if v.dur_secs > 0.1 {
            (v.pos_secs.clamp(0.0, v.dur_secs) / v.dur_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let fx = bar_left + bar_w * frac;
        if fx > bar_left {
            p.rect_filled(
                Rect::from_min_max(pos2(bar_left, bar_top), pos2(fx, bar_bot)),
                CornerRadius { nw: 0, ne: 0, sw: 10, se: if frac > 0.98 { 10 } else { 0 } },
                YT_RED,
            );
        }
        if active_bar {
            let cy = bar_top + bh * 0.5;
            p.circle_filled(pos2(fx.clamp(bar_left + 4.0, bar_right - 4.0), cy), 6.0, YT_RED);
            if v.dur_secs > 0.1 {
                if let Some(pt) = ui.ctx().input(|i| i.pointer.hover_pos()) {
                    let hf = ((pt.x - bar_left) / bar_w).clamp(0.0, 1.0);
                    let hsec = (hf as f64 * v.dur_secs).round() as u64;
                    let dsec = v.dur_secs.round() as u64;
                    let lbl = format!("{} / {}", format_duration(hsec), format_duration(dsec));
                    let tx = pt.x.clamp(bar_left + 38.0, bar_right - 38.0);
                    let tr = Rect::from_center_size(pos2(tx, bar_top - 16.0), vec2(74.0, 20.0));
                    p.rect_filled(tr, CornerRadius::same(4), Color32::from_rgba_unmultiplied(15, 15, 15, 220));
                    p.text(tr.center(), egui::Align2::CENTER_CENTER, lbl, egui::FontId::proportional(11.0), Color32::WHITE);
                }
            }
        }
        if (seek_resp.clicked() || seek_resp.dragged()) && v.dur_secs > 0.1 {
            if let Some(pt) = seek_resp.interact_pointer_pos() {
                let f = ((pt.x - bar_left) / bar_w).clamp(0.0, 1.0);
                intents.push(UiIntent::SeekTo(f as f64 * v.dur_secs));
            }
        }
        if v.is_playing {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

/// Authentic YouTube floating bottom-right Miniplayer card shown when navigating away from Watch!
pub fn render_miniplayer(
    ctx: &egui::Context,
    video: &VideoItem,
    is_playing: bool,
    pos_secs: f64,
    dur_secs: f64,
    video_texture: Option<&TextureHandle>,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let screen = ctx.screen_rect();
    let mw = 320.0_f32;
    let mh = 230.0_f32;
    let pos = pos2(
        (screen.right() - mw - 20.0).max(16.0),
        (screen.bottom() - mh - 20.0).max(72.0),
    );
    egui::Area::new(egui::Id::new("yt_floating_miniplayer"))
        .order(egui::Order::Foreground)
        .fade_in(false)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            // Subtle elevation drop shadow frame so the floating miniplayer cleanly lifts above Home cards
            Frame::new()
                .fill(Color32::from_rgb(24, 24, 24))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(64, 64, 64)))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 2,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 175),
                })
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_width(mw);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // 16:9 Live Video Preview with hover overlay controls (Expand / Play-Pause / Next / Close)
                    let (vrect, vresp) = ui.allocate_exact_size(vec2(mw, 180.0), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(vrect, CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }, Color32::BLACK);
                    if let Some(tex) = video_texture {
                        egui::Image::new((tex.id(), vrect.size()))
                            .corner_radius(CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 })
                            .paint_at(ui, vrect);
                    } else if let Some(poster) = images.get_or_load_wide(video.local_thumb_path.as_deref(), video.thumbnail_url.as_deref()) {
                        egui::Image::new((poster.id(), vrect.size()))
                            .corner_radius(CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 })
                            .paint_at(ui, vrect);
                    }
                    let over_vid = ui
                        .ctx()
                        .input(|i| i.pointer.hover_pos().map(|pt| vrect.contains(pt)).unwrap_or(false));
                    if over_vid || !is_playing {
                        p.rect_filled(
                            vrect,
                            CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 },
                            Color32::from_rgba_unmultiplied(0, 0, 0, 95),
                        );
                        // Top-left Expand icon
                        let exp_r = Rect::from_center_size(pos2(vrect.left() + 22.0, vrect.top() + 22.0), Vec2::splat(30.0));
                        let exp_resp = ui.interact(exp_r, ui.id().with("mp_exp"), Sense::click()).on_hover_text("Expand");
                        if exp_resp.hovered() {
                            p.circle_filled(exp_r.center(), 15.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36));
                        }
                        paint_icon(p, exp_r.center(), 15.0, Icon::Expand, Color32::WHITE);
                        if exp_resp.clicked() {
                            intents.push(UiIntent::GoToPage(NavPage::Watch));
                        }

                        // Center Play/Pause circle
                        let pp_r = Rect::from_center_size(vrect.center(), Vec2::splat(44.0));
                        let pp_resp = ui.interact(pp_r, ui.id().with("mp_pp"), Sense::click());
                        p.circle_filled(pp_r.center(), 22.0, Color32::from_rgba_unmultiplied(0, 0, 0, if pp_resp.hovered() { 185 } else { 130 }));
                        paint_icon(p, pp_r.center(), 19.0, if is_playing { Icon::Pause } else { Icon::Play }, Color32::WHITE);
                        if pp_resp.clicked() {
                            intents.push(UiIntent::TogglePlayPause);
                        }

                        // Center-right Next video circle
                        let nxt_r = Rect::from_center_size(pos2(vrect.center().x + 54.0, vrect.center().y), Vec2::splat(34.0));
                        let nxt_resp = ui.interact(nxt_r, ui.id().with("mp_nxt"), Sense::click()).on_hover_text("Next");
                        if nxt_resp.hovered() {
                            p.circle_filled(nxt_r.center(), 16.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36));
                        }
                        paint_icon(p, nxt_r.center(), 15.0, Icon::Next, Color32::WHITE);
                        if nxt_resp.clicked() {
                            intents.push(UiIntent::PlayNext);
                        }
                    }
                    // Thin YouTube red progress bar along bottom edge of Miniplayer video
                    let frac = if dur_secs > 0.1 { (pos_secs / dur_secs).clamp(0.0, 1.0) as f32 } else { 0.0 };
                    p.rect_filled(Rect::from_min_max(pos2(vrect.left(), vrect.bottom() - 3.0), vrect.max), CornerRadius::ZERO, Color32::from_rgba_unmultiplied(255, 255, 255, 50));
                    if frac > 0.0 {
                        p.rect_filled(Rect::from_min_max(pos2(vrect.left(), vrect.bottom() - 3.0), pos2(vrect.left() + vrect.width() * frac, vrect.bottom())), CornerRadius::ZERO, YT_RED);
                    }
                    if vresp.clicked() {
                        intents.push(UiIntent::GoToPage(NavPage::Watch));
                    }

                    // Bottom compact strip: Title + Play/Pause + PiP + Close
                    Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(mw - 122.0);
                                if ui
                                    .add(egui::Label::new(RichText::new(&video.title).size(13.0).strong().color(TEXT_PRIMARY)).truncate().sense(Sense::click()))
                                    .clicked()
                                {
                                    intents.push(UiIntent::GoToPage(NavPage::Watch));
                                }
                                ui.add(egui::Label::new(RichText::new(&video.channel_name).size(11.5).color(TEXT_SECONDARY)).truncate());
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, Icon::Close, 14.0, 28.0, TEXT_SECONDARY, Color32::WHITE, "Close miniplayer").clicked() {
                                    intents.push(UiIntent::StopPlayback);
                                }
                                if icon_button(ui, Icon::Pip, 14.0, 28.0, TEXT_PRIMARY, Color32::WHITE, "Pop out PiP").clicked() {
                                    intents.push(UiIntent::TogglePip);
                                }
                                if icon_button(ui, if is_playing { Icon::Pause } else { Icon::Play }, 14.0, 28.0, Color32::WHITE, Color32::WHITE, "Play/Pause").clicked() {
                                    intents.push(UiIntent::TogglePlayPause);
                                }
                            });
                        });
                    });
                });
        });
}

fn shorts_action_circle(ui: &mut Ui, icon: Icon, label: &str, active: bool) -> egui::Response {
    let mut clicked_resp = None;
    ui.allocate_ui_with_layout(
        vec2(60.0, if label.is_empty() { 50.0 } else { 68.0 }),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
            let fill = if active {
                TEXT_PRIMARY
            } else if resp.hovered() {
                BG_CHIP_HOVER
            } else {
                BG_CHIP
            };
            ui.painter().circle_filled(r.center(), 24.0, fill);
            paint_icon(
                ui.painter(),
                r.center(),
                19.0,
                icon,
                if active { Color32::BLACK } else { TEXT_PRIMARY },
            );
            if !label.is_empty() {
                ui.add_space(2.0);
                ui.label(RichText::new(label).size(11.5).color(TEXT_PRIMARY));
            }
            clicked_resp = Some(resp);
        },
    );
    clicked_resp.unwrap()
}

fn shorts_nav_circle(ui: &mut Ui, icon: Icon, tooltip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
    let fill = if resp.hovered() { BG_CHIP_HOVER } else { BG_CHIP };
    ui.painter().circle_filled(r.center(), 28.0, fill);
    paint_icon(ui.painter(), r.center(), 22.0, icon, TEXT_PRIMARY);
    resp.on_hover_text(tooltip)
}

/// Complete 1:1 Desktop YouTube Channel Page (`Home | Videos | Shorts | Live | Playlists | Posts | 🔍`),
/// matching `www.youtube.com/@handle` with banner, circular avatar, bio + `...more` modal, links,
/// Home shelves (For You, Videos, Featured Channels, Posts previews, Custom Playlists), Playlists
/// grid (`≡ N videos` + View full playlist), Community Posts feed, and inline Channel Search!
pub fn render_channel(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    let ch_scroll_key = v
        .channel_info
        .map(|c| (c.channel_id.as_str(), c.active_tab))
        .unwrap_or(("", ChannelTabKind::Home));
    ScrollArea::vertical()
        .id_salt(("yt_channel_scroll", ch_scroll_key))
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if v.channel_loading && v.channel_info.is_none() {
                render_skeleton_grid(ui);
                return;
            }
            let Some(ch) = v.channel_info else {
                ui.label(RichText::new("Channel not found").color(TEXT_SECONDARY));
                return;
            };

            let outer_w = (ui.available_width() - 16.0).max(400.0);
            let content_w = (outer_w - 48.0).clamp(380.0, 1284.0);
            let side_pad = ((outer_w - content_w) * 0.5).max(0.0);

            ui.horizontal(|ui| {
                if side_pad > 1.0 {
                    ui.add_space(side_pad);
                }
                ui.allocate_ui_with_layout(
                    vec2(content_w, 10.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_width(content_w);

                        // 1. Rounded Channel Banner (1284x207, 16px rounded corners — crisp 1280x212 banner decode!)
                        if let Some(ref banner_url) = ch.banner_url {
                            let btex = v.images.get_or_load_banner(None, Some(banner_url));
                            let bh = (content_w / 6.2).clamp(115.0, 207.0);
                            let _ = draw_thumb(ui, btex.as_ref(), vec2(content_w, bh), 16);
                            ui.add_space(20.0);
                        }

                        // 2. Channel Header (160px circular avatar + 36px bold title, @handle · subs · videos, bio ...more, links, Subscribe)
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 24.0;
                            let av = v.images.get_or_load(None, ch.avatar_url.as_deref());
                            let _ = draw_avatar_circle(ui, av.as_ref(), 160.0, &ch.name);

                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 5.0;
                                ui.set_max_width((content_w - 190.0).max(240.0));
                                ui.label(RichText::new(&ch.name).size(36.0).strong().color(TEXT_PRIMARY));

                                // Authentic desktop YouTube Channel metadata: bold white @handle + muted stats!
                                if ch.handle.is_some() || ch.subscriber_count.is_some() || ch.video_count.is_some() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if let Some(ref h) = ch.handle {
                                            ui.label(RichText::new(h).size(13.5).strong().color(TEXT_PRIMARY));
                                        }
                                        if let Some(ref s) = ch.subscriber_count {
                                            if ch.handle.is_some() {
                                                ui.label(RichText::new("•").size(13.0).color(TEXT_SECONDARY));
                                            }
                                            ui.label(RichText::new(s).size(13.5).color(TEXT_SECONDARY));
                                        }
                                        if let Some(ref vc) = ch.video_count {
                                            if ch.handle.is_some() || ch.subscriber_count.is_some() {
                                                ui.label(RichText::new("•").size(13.0).color(TEXT_SECONDARY));
                                            }
                                            ui.label(RichText::new(vc).size(13.5).color(TEXT_SECONDARY));
                                        }
                                    });
                                }

                                if let Some(ref d) = ch.description {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let mut short = d.replace('\n', " ");
                                        if short.len() > 86 {
                                            let mut end = 86;
                                            while !short.is_char_boundary(end) {
                                                end -= 1;
                                            }
                                            short.truncate(end);
                                        }
                                        ui.label(RichText::new(short.trim()).size(13.5).color(TEXT_SECONDARY));
                                        if ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new("...more").size(13.5).strong().color(TEXT_PRIMARY),
                                                )
                                                .sense(Sense::click()),
                                            )
                                            .clicked()
                                        {
                                            *v.channel_about_open = true;
                                        }
                                    });
                                }

                                if let Some(ref links) = ch.links_text {
                                    if ui
                                        .add(
                                            egui::Label::new(RichText::new(links).size(13.0).color(GREEN_OK))
                                                .sense(Sense::click()),
                                        )
                                        .clicked()
                                    {
                                        *v.channel_about_open = true;
                                    }
                                }

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let btn = egui::Button::new(
                                        RichText::new(if ch.is_subscribed { "Subscribed" } else { "Subscribe" })
                                            .size(13.5)
                                            .strong()
                                            .color(if ch.is_subscribed { TEXT_PRIMARY } else { Color32::BLACK }),
                                    )
                                    .fill(if ch.is_subscribed { BG_CHIP } else { TEXT_PRIMARY })
                                    .corner_radius(CornerRadius::same(18))
                                    .min_size(vec2(108.0, 36.0));
                                    if ui.add(btn).clicked() {
                                        intents.push(UiIntent::ToggleSubscribe {
                                            channel_id: ch.channel_id.clone(),
                                            subscribe: !ch.is_subscribed,
                                        });
                                    }
                                });
                            });
                        });

                        ui.add_space(18.0);

                        // 3. Authentic Horizontal Channel Tab Bar (Home | Videos | Shorts | Live | Playlists | Posts | 🔍)
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 24.0;
                            let tabs: Vec<(ChannelTabKind, String, Option<String>)> = if ch.tabs.is_empty() {
                                vec![
                                    (ChannelTabKind::Home, "Home".into(), None),
                                    (ChannelTabKind::Videos, "Videos".into(), None),
                                    (ChannelTabKind::Shorts, "Shorts".into(), None),
                                    (ChannelTabKind::Live, "Live".into(), None),
                                    (ChannelTabKind::Playlists, "Playlists".into(), None),
                                    (ChannelTabKind::Posts, "Posts".into(), None),
                                ]
                            } else {
                                ch.tabs
                                    .iter()
                                    .map(|t| (t.kind, t.title.clone(), t.params.clone()))
                                    .collect()
                            };

                            for (kind, title, params) in tabs {
                                let is_sel = ch.active_tab == kind;
                                let tw = (title.len() as f32 * 8.6 + 12.0).max(48.0);
                                let (tr, tresp) = ui.allocate_exact_size(vec2(tw, 48.0), Sense::click());
                                let col = if is_sel {
                                    Color32::WHITE
                                } else if tresp.hovered() {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                };
                                ui.painter().text(
                                    tr.center(),
                                    egui::Align2::CENTER_CENTER,
                                    &title,
                                    egui::FontId::proportional(15.0),
                                    col,
                                );
                                if is_sel {
                                    ui.painter().rect_filled(
                                        Rect::from_min_max(pos2(tr.left(), tr.bottom() - 2.5), tr.max),
                                        CornerRadius::ZERO,
                                        Color32::WHITE,
                                    );
                                }
                                if tresp.clicked() {
                                    intents.push(UiIntent::SelectChannelTab {
                                        channel_id: ch.channel_id.clone(),
                                        kind,
                                        params,
                                    });
                                }
                            }

                            // Inline Channel Search Icon + Expandable Input (exact youtube.com!)
                            if icon_button(
                                ui,
                                Icon::Search,
                                17.0,
                                36.0,
                                if *v.channel_search_open || ch.active_tab == ChannelTabKind::Search {
                                    Color32::WHITE
                                } else {
                                    TEXT_SECONDARY
                                },
                                Color32::WHITE,
                                "Search in channel",
                            )
                            .clicked()
                            {
                                *v.channel_search_open = !*v.channel_search_open;
                            }

                            if *v.channel_search_open {
                                let te = ui.add(
                                    egui::TextEdit::singleline(v.channel_search_query)
                                        .hint_text("Search")
                                        .desired_width(180.0),
                                );
                                if te.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    && !v.channel_search_query.trim().is_empty()
                                {
                                    intents.push(UiIntent::SearchInChannel {
                                        channel_id: ch.channel_id.clone(),
                                        query: v.channel_search_query.trim().to_string(),
                                    });
                                }
                            }
                        });

                        ui.separator();
                        ui.add_space(16.0);

                        if v.channel_loading {
                            render_skeleton_grid(ui);
                            return;
                        }

                        // 4. Active Tab Content
                        match ch.active_tab {
                            ChannelTabKind::Home => {
                                render_channel_home_tab(ui, ch, content_w, v.images, intents);
                            }
                            ChannelTabKind::Videos | ChannelTabKind::Live => {
                                let vids = if ch.active_tab == ChannelTabKind::Live {
                                    &ch.live_videos
                                } else {
                                    &ch.videos
                                };
                                render_channel_videos_grid(ui, ch, vids, content_w, v.images, intents);
                            }
                            ChannelTabKind::Shorts => {
                                render_channel_shorts_grid(ui, &ch.shorts, content_w, v.images, intents);
                            }
                            ChannelTabKind::Playlists => {
                                render_channel_playlists_grid(ui, &ch.playlists, content_w, v.images, intents);
                            }
                            ChannelTabKind::Posts => {
                                render_channel_posts_feed(ui, &ch.posts, content_w, v.images);
                            }
                            ChannelTabKind::Search => {
                                render_channel_search_results(ui, &ch.search_results, content_w, v.images, intents);
                            }
                        }
                        ui.add_space(28.0);
                    },
                );
            });
        });

    // Authentic Dark YouTube Channel About (`...more`) Modal with dark scrim
    if *v.channel_about_open {
        if let Some(ch) = v.channel_info {
            let screen = ui.ctx().screen_rect();
            let scrim = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("yt_ch_about_scrim"),
            ));
            scrim.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 165));
            let area = egui::Area::new(egui::Id::new("yt_ch_about_modal"))
                .order(egui::Order::Tooltip)
                .fade_in(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ui.ctx(), |ui| {
                    Frame::new()
                        .fill(Color32::from_rgb(33, 33, 33))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 56, 56)))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(20))
                        .show(ui, |ui| {
                            ui.set_width(480.0_f32.min(screen.width() - 48.0));
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&ch.name).size(19.0).strong().color(Color32::WHITE));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if icon_button(ui, Icon::Close, 16.0, 32.0, TEXT_SECONDARY, Color32::WHITE, "Close").clicked() {
                                        *v.channel_about_open = false;
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(10.0);
                            ScrollArea::vertical()
                                .drag_to_scroll(false)
                                .max_height(420.0)
                                .show(ui, |ui| {
                                if let Some(ref d) = ch.description {
                                    ui.label(RichText::new("Description").size(15.0).strong().color(TEXT_PRIMARY));
                                    ui.add_space(4.0);
                                    ui.add(egui::Label::new(RichText::new(d).size(13.5).color(TEXT_SECONDARY)).wrap());
                                    ui.add_space(14.0);
                                }
                                if let Some(ref links) = ch.links_text {
                                    ui.label(RichText::new("Links").size(15.0).strong().color(TEXT_PRIMARY));
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(links).size(13.5).color(GREEN_OK));
                                    ui.add_space(14.0);
                                }
                                ui.label(RichText::new("More info").size(15.0).strong().color(TEXT_PRIMARY));
                                ui.add_space(4.0);
                                if let Some(ref h) = ch.handle {
                                    ui.label(RichText::new(format!("www.youtube.com/{h}")).size(13.0).color(TEXT_SECONDARY));
                                }
                                if let Some(ref s) = ch.subscriber_count {
                                    ui.label(RichText::new(s).size(13.0).color(TEXT_SECONDARY));
                                }
                                if let Some(ref vc) = ch.video_count {
                                    ui.label(RichText::new(vc).size(13.0).color(TEXT_SECONDARY));
                                }
                            });
                        });
                });
            if ui.ctx().input(|i| i.pointer.any_pressed()) {
                if let Some(pt) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                    if !area.response.rect.contains(pt) {
                        *v.channel_about_open = false;
                    }
                }
            }
        }
    }
}

fn render_channel_home_tab(
    ui: &mut Ui,
    ch: &ChannelInfo,
    content_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    if ch.home_shelves.is_empty() {
        render_channel_videos_grid(ui, ch, &ch.videos, content_w, images, intents);
        return;
    }

    for (s_idx, shelf) in ch.home_shelves.iter().enumerate() {
        let is_hero = shelf.title.eq_ignore_ascii_case("For You");
        let visible_vids = if is_hero {
            ((content_w / 285.0).floor() as usize).clamp(2, 4)
        } else {
            ((content_w / 210.0).floor() as usize).clamp(2, 5)
        };
        let off_id = egui::Id::new(("ch_shelf_off", &ch.channel_id, s_idx));
        let mut shelf_off: usize = ui.ctx().data(|d| d.get_temp(off_id).unwrap_or(0));
        let max_off = shelf.videos.len().saturating_sub(visible_vids);
        if shelf_off > max_off {
            shelf_off = max_off;
        }

        // Shelf Header + optional `▶ Play all` + flush-right `<` `>` carousel buttons (zero clipped mid-cards!)
        ui.allocate_ui_with_layout(
            vec2(content_w, 36.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(content_w);
                ui.label(RichText::new(&shelf.title).size(19.0).strong().color(TEXT_PRIMARY));
                if shelf.videos.len() > 1 || shelf.play_all_playlist_id.is_some() {
                    ui.add_space(10.0);
                    if yt_icon_pill_btn(ui, Icon::Play, "Play all", false, "Play all videos in this shelf").clicked() {
                        if !shelf.videos.is_empty() {
                            intents.push(UiIntent::PlayPlaylist {
                                videos: shelf.videos.clone(),
                                start_index: 0,
                            });
                        } else if let Some(ref pid) = shelf.play_all_playlist_id {
                            intents.push(UiIntent::OpenPlaylist(pid.clone()));
                        }
                    }
                }
                if shelf.videos.len() > visible_vids {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_next = shelf_off < max_off;
                        if circular_chevron_btn(ui, Icon::ChevronRight, can_next, "Next").clicked() && can_next {
                            shelf_off = (shelf_off + visible_vids).min(max_off);
                        }
                        ui.add_space(6.0);
                        let can_prev = shelf_off > 0;
                        if circular_chevron_btn(ui, Icon::ChevronLeft, can_prev, "Previous").clicked() && can_prev {
                            shelf_off = shelf_off.saturating_sub(visible_vids);
                        }
                    });
                }
            },
        );
        ui.ctx().data_mut(|d| d.insert_temp(off_id, shelf_off));
        ui.add_space(12.0);

        if !shelf.videos.is_empty() {
            let gap = 14.0_f32;
            let card_w = ((content_w - gap * (visible_vids.saturating_sub(1) as f32)) / visible_vids as f32).max(180.0);
            let end = (shelf_off + visible_vids).min(shelf.videos.len());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for item in &shelf.videos[shelf_off..end] {
                    render_channel_video_card(ui, item, card_w, images, intents);
                }
            });
        }

        if !shelf.channels.is_empty() {
            let horiz_intent = ui.input(|i| i.modifiers.shift || i.smooth_scroll_delta.x.abs() > 0.1);
            ScrollArea::horizontal()
                .id_salt(("ch_shelf_chs", s_idx))
                .drag_to_scroll(false)
                .enable_scrolling(horiz_intent)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 28.0;
                        for fc in &shelf.channels {
                            ui.allocate_ui_with_layout(
                                vec2(150.0, 210.0),
                                egui::Layout::top_down(egui::Align::Center),
                                |ui| {
                                    let av = images.get_or_load(None, fc.avatar_url.as_deref());
                                    if draw_avatar_circle(ui, av.as_ref(), 102.0, &fc.name).clicked() {
                                        intents.push(UiIntent::OpenChannel(fc.channel_id.clone()));
                                    }
                                    ui.add_space(8.0);
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(&fc.name).size(13.5).strong().color(TEXT_PRIMARY),
                                            )
                                            .truncate()
                                            .sense(Sense::click()),
                                        )
                                        .clicked()
                                    {
                                        intents.push(UiIntent::OpenChannel(fc.channel_id.clone()));
                                    }
                                    if let Some(ref sub) = fc.subscriber_count {
                                        ui.label(RichText::new(sub).size(12.0).color(TEXT_SECONDARY));
                                    }
                                    ui.add_space(6.0);
                                    let btn = egui::Button::new(
                                        RichText::new(if fc.is_subscribed { "Subscribed" } else { "Subscribe" })
                                            .size(12.5)
                                            .strong()
                                            .color(TEXT_PRIMARY),
                                    )
                                    .fill(BG_CHIP)
                                    .corner_radius(CornerRadius::same(16))
                                    .min_size(vec2(96.0, 30.0));
                                    if ui.add(btn).clicked() {
                                        intents.push(UiIntent::ToggleSubscribe {
                                            channel_id: fc.channel_id.clone(),
                                            subscribe: !fc.is_subscribed,
                                        });
                                    }
                                },
                            );
                        }
                    });
                });
        }

        if !shelf.posts.is_empty() {
            // 3-column Community Post preview cards on Channel Home (matches screenshot!)
            let pcard_w = ((content_w - 28.0) / 3.0).clamp(280.0, 412.0);
            let horiz_intent = ui.input(|i| i.modifiers.shift || i.smooth_scroll_delta.x.abs() > 0.1);
            ScrollArea::horizontal()
                .id_salt(("ch_shelf_posts", s_idx))
                .drag_to_scroll(false)
                .enable_scrolling(horiz_intent)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        for post in shelf.posts.iter().take(6) {
                            render_channel_post_preview_card(ui, post, pcard_w, images);
                        }
                    });
                });
        }

        if !shelf.playlists.is_empty() {
            let horiz_intent = ui.input(|i| i.modifiers.shift || i.smooth_scroll_delta.x.abs() > 0.1);
            ScrollArea::horizontal()
                .id_salt(("ch_shelf_pl", s_idx))
                .drag_to_scroll(false)
                .enable_scrolling(horiz_intent)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for pl in &shelf.playlists {
                            render_playlist_card(ui, pl, 210.0, images, intents);
                        }
                    });
                });
        }

        ui.add_space(18.0);
        ui.separator();
        ui.add_space(16.0);
    }
}

fn render_channel_video_card(
    ui: &mut Ui,
    item: &VideoItem,
    card_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let thumb_h = (card_w * 9.0 / 16.0).round();
    ui.allocate_ui_with_layout(
        vec2(card_w, thumb_h + 78.0),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let tex = images.get_or_load_wide(
                item.local_thumb_path.as_deref(),
                item.thumbnail_url.as_deref(),
            );
            let resp = draw_thumb(ui, tex.as_ref(), vec2(card_w, thumb_h), 10);
            let r = resp.rect;
            let dur = item.duration_display();
            if !dur.is_empty() {
                let bw = (dur.len() as f32 * 6.8 + 10.0).max(32.0);
                let br = Rect::from_min_max(
                    pos2(r.right() - bw - 6.0, r.bottom() - 22.0),
                    pos2(r.right() - 6.0, r.bottom() - 5.0),
                );
                ui.painter().rect_filled(
                    br,
                    CornerRadius::same(4),
                    if item.is_live { YT_RED } else { Color32::from_rgba_unmultiplied(0, 0, 0, 210) },
                );
                ui.painter().text(
                    br.center(),
                    egui::Align2::CENTER_CENTER,
                    &dur,
                    egui::FontId::proportional(11.0),
                    Color32::WHITE,
                );
            }
            if resp.clicked() {
                intents.push(UiIntent::OpenVideo(item.clone()));
            }
            ui.add_space(7.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let tw = (card_w - 24.0).max(110.0);
                let max_ch = ((tw / 7.0) * 1.9).clamp(36.0, 66.0) as usize;
                let clamped = clamp_two_lines(&item.title, max_ch);
                ui.allocate_ui(vec2(tw, 40.0), |ui| {
                    ui.set_max_width(tw);
                    if ui
                        .add(
                            egui::Label::new(RichText::new(clamped).size(13.5).strong().color(TEXT_PRIMARY))
                                .wrap()
                                .sense(Sense::click()),
                        )
                        .clicked()
                    {
                        intents.push(UiIntent::OpenVideo(item.clone()));
                    }
                });
                let mb = icon_button(ui, Icon::MoreVert, 14.0, 20.0, TEXT_SECONDARY, Color32::WHITE, "More actions");
                let pid = mb.id.with("ch_vid_menu");
                if mb.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(pid));
                }
                egui::popup_below_widget(ui, pid, &mb, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgb(40, 40, 40))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(0, 6))
                        .show(ui, |ui| {
                            ui.set_min_width(184.0);
                            if yt_popup_menu_row(ui, Icon::WatchLater, "Save to Watch later") {
                                intents.push(UiIntent::ToggleWatchLater(item.clone()));
                            }
                            if yt_popup_menu_row(ui, Icon::Downloads, "Download") {
                                intents.push(UiIntent::DownloadVideo(item.clone()));
                            }
                            if yt_popup_menu_row(ui, Icon::Share, "Share") {
                                intents.push(UiIntent::OpenShareModal(item.clone()));
                            }
                        });
                });
            });
            ui.add_space(3.0);
            let meta = item.meta_line();
            if !meta.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(meta).size(12.0).color(TEXT_SECONDARY)).truncate(),
                );
            }
        },
    );
}

fn render_channel_videos_grid(
    ui: &mut Ui,
    ch: &ChannelInfo,
    videos: &[VideoItem],
    content_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    if !ch.sort_chips.is_empty() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for chip in &ch.sort_chips {
                let btn = egui::Button::new(
                    RichText::new(&chip.label)
                        .size(13.0)
                        .strong()
                        .color(if chip.is_selected { Color32::BLACK } else { TEXT_PRIMARY }),
                )
                .fill(if chip.is_selected { TEXT_PRIMARY } else { BG_CHIP })
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(0.0, 32.0));
                if ui.add(btn).clicked() {
                    intents.push(UiIntent::SelectChannelSortChip {
                        channel_id: ch.channel_id.clone(),
                        label: chip.label.clone(),
                        token: chip.token.clone(),
                    });
                }
            }
        });
        ui.add_space(14.0);
    }

    if videos.is_empty() {
        ui.label(RichText::new("This channel has no videos in this tab yet.").size(14.0).color(TEXT_SECONDARY));
        return;
    }

    let cols = ((content_w / 295.0).floor() as usize).clamp(1, 4);
    let gap = 16.0_f32;
    let card_w = ((content_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(210.0);
    for chunk in videos.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in chunk {
                render_channel_video_card(ui, item, card_w, images, intents);
            }
        });
        ui.add_space(16.0);
    }
}

fn render_channel_shorts_grid(
    ui: &mut Ui,
    shorts: &[VideoItem],
    content_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    if shorts.is_empty() {
        ui.label(RichText::new("No Shorts on this channel.").size(14.0).color(TEXT_SECONDARY));
        return;
    }
    let cols = ((content_w / 205.0).floor() as usize).clamp(2, 6);
    let gap = 14.0_f32;
    let card_w = ((content_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(150.0);
    let card_h = (card_w * 16.0 / 9.0).round();
    for chunk in shorts.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for s in chunk {
                ui.allocate_ui_with_layout(
                    vec2(card_w, card_h + 56.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let tex = images.get_or_load_portrait(None, s.thumbnail_url.as_deref());
                        if draw_thumb(ui, tex.as_ref(), vec2(card_w, card_h), 12).clicked() {
                            let mut sh = s.clone();
                            sh.is_short = true;
                            intents.push(UiIntent::OpenVideo(sh));
                        }
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(RichText::new(&s.title).size(13.0).strong().color(TEXT_PRIMARY))
                                .truncate(),
                        );
                        if let Some(ref vw) = s.view_count_text {
                            ui.label(RichText::new(vw).size(12.0).color(TEXT_SECONDARY));
                        }
                    },
                );
            }
        });
        ui.add_space(16.0);
    }
}

fn render_playlist_card(
    ui: &mut Ui,
    pl: &ChannelPlaylistCard,
    card_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let thumb_h = (card_w * 9.0 / 16.0).round();
    ui.allocate_ui_with_layout(
        vec2(card_w, thumb_h + 76.0),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            // Subtle stacked playlist tab bar above thumbnail (exact youtube.com!)
            let (stack_r, _) = ui.allocate_exact_size(vec2(card_w, 5.0), Sense::hover());
            let top_bar = Rect::from_min_max(
                pos2(stack_r.left() + 8.0, stack_r.top()),
                pos2(stack_r.right() - 8.0, stack_r.bottom() - 1.0),
            );
            ui.painter().rect_filled(top_bar, CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, Color32::from_rgb(66, 66, 66));

            let tex = images.get_or_load_wide(None, pl.thumbnail_url.as_deref());
            let resp = draw_thumb(ui, tex.as_ref(), vec2(card_w, thumb_h), 10);
            let r = resp.rect;
            if !pl.video_count_text.is_empty() {
                let bw = (pl.video_count_text.len() as f32 * 6.8 + 26.0).max(66.0);
                let br = Rect::from_min_max(
                    pos2(r.right() - bw - 6.0, r.bottom() - 24.0),
                    pos2(r.right() - 6.0, r.bottom() - 6.0),
                );
                ui.painter().rect_filled(br, CornerRadius::same(5), Color32::from_rgba_unmultiplied(12, 12, 12, 220));
                paint_icon(ui.painter(), pos2(br.left() + 11.0, br.center().y), 11.0, Icon::Playlist, Color32::WHITE);
                ui.painter().text(
                    pos2(br.left() + 21.0, br.center().y),
                    egui::Align2::LEFT_CENTER,
                    &pl.video_count_text,
                    egui::FontId::proportional(11.0),
                    Color32::WHITE,
                );
            }
            if resp.clicked() {
                intents.push(UiIntent::OpenPlaylist(pl.playlist_id.clone()));
            }
            ui.add_space(7.0);
            if ui
                .add(
                    egui::Label::new(RichText::new(&pl.title).size(13.5).strong().color(TEXT_PRIMARY))
                        .truncate()
                        .sense(Sense::click()),
                )
                .clicked()
            {
                intents.push(UiIntent::OpenPlaylist(pl.playlist_id.clone()));
            }
            ui.add_space(2.0);
            ui.label(RichText::new("Playlist").size(12.0).color(TEXT_SECONDARY));
            if ui
                .add(
                    egui::Label::new(RichText::new("View full playlist").size(12.0).strong().color(TEXT_SECONDARY))
                        .sense(Sense::click()),
                )
                .clicked()
            {
                intents.push(UiIntent::OpenPlaylist(pl.playlist_id.clone()));
            }
        },
    );
}

fn render_channel_playlists_grid(
    ui: &mut Ui,
    playlists: &[ChannelPlaylistCard],
    content_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    if playlists.is_empty() {
        ui.label(RichText::new("This channel has no playlists.").size(14.0).color(TEXT_SECONDARY));
        return;
    }
    ui.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        paint_icon(ui.painter(), ir.center(), 15.0, Icon::Sort, TEXT_PRIMARY);
        ui.label(RichText::new("Sort by").size(13.5).strong().color(TEXT_PRIMARY));
    });
    ui.add_space(12.0);
    let cols = ((content_w / 216.0).floor() as usize).clamp(2, 6);
    let gap = 14.0_f32;
    let card_w = ((content_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(176.0);
    for chunk in playlists.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for pl in chunk {
                render_playlist_card(ui, pl, card_w, images, intents);
            }
        });
        ui.add_space(16.0);
    }
}

fn render_channel_post_preview_card(
    ui: &mut Ui,
    post: &ChannelPost,
    card_w: f32,
    images: &mut ImageCache,
) {
    Frame::new()
        .fill(Color32::from_rgb(20, 20, 20))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(46, 46, 46)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width((card_w - 28.0).max(200.0));
            ui.horizontal(|ui| {
                let av = images.get_or_load_row(None, post.author_avatar_url.as_deref());
                let _ = draw_avatar_circle(ui, av.as_ref(), 24.0, &post.author);
                ui.label(RichText::new(&post.author).size(12.5).strong().color(TEXT_PRIMARY));
                ui.label(RichText::new(format!("•  {}", post.published_text)).size(12.0).color(TEXT_SECONDARY));
            });
            ui.add_space(8.0);
            ui.horizontal_top(|ui| {
                let text_w = if post.image_url.is_some() {
                    (card_w - 150.0).max(120.0)
                } else {
                    (card_w - 34.0).max(160.0)
                };
                ui.allocate_ui(vec2(text_w, 96.0), |ui| {
                    ui.add(egui::Label::new(RichText::new(&post.text).size(13.0).color(TEXT_PRIMARY)).wrap());
                });
                if let Some(ref img) = post.image_url {
                    ui.add_space(8.0);
                    let tex = images.get_or_load(None, Some(img));
                    let _ = draw_thumb(ui, tex.as_ref(), vec2(96.0, 96.0), 8);
                }
            });
            ui.add_space(10.0);
            render_post_footer(ui, post);
        });
}

fn render_channel_posts_feed(
    ui: &mut Ui,
    posts: &[ChannelPost],
    content_w: f32,
    images: &mut ImageCache,
) {
    if posts.is_empty() {
        ui.label(RichText::new("No community posts on this channel.").size(14.0).color(TEXT_SECONDARY));
        return;
    }
    let feed_w = content_w.min(640.0);
    for post in posts {
        Frame::new()
            .fill(Color32::from_rgb(18, 18, 18))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(44, 44, 44)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width((feed_w - 32.0).max(260.0));
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let av = images.get_or_load_row(None, post.author_avatar_url.as_deref());
                    let _ = draw_avatar_circle(ui, av.as_ref(), 40.0, &post.author);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.set_max_width((feed_w - 92.0).max(220.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&post.author).size(13.5).strong().color(TEXT_PRIMARY));
                            ui.label(RichText::new(&post.published_text).size(12.5).color(TEXT_SECONDARY));
                        });
                        if !post.text.is_empty() {
                            ui.add(egui::Label::new(RichText::new(&post.text).size(14.0).color(TEXT_PRIMARY)).wrap());
                        }
                        if let Some(ref img) = post.image_url {
                            let img_w = (feed_w - 104.0).min(520.0);
                            let img_h = (img_w * 0.68).clamp(220.0, 420.0);
                            let tex = images.get_or_load_wide(None, Some(img));
                            let _ = draw_thumb(ui, tex.as_ref(), vec2(img_w, img_h), 12);
                        }
                        if !post.poll_choices.is_empty() {
                            for choice in &post.poll_choices {
                                Frame::new()
                                    .fill(BG_CHIP)
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(64, 64, 64)))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_min_width((feed_w - 140.0).max(180.0));
                                        ui.label(RichText::new(choice).size(13.0).color(TEXT_PRIMARY));
                                    });
                            }
                        }
                        render_post_footer(ui, post);
                    });
                });
            });
        ui.add_space(16.0);
    }
}

fn render_post_footer(ui: &mut Ui, post: &ChannelPost) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (lr, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        paint_icon(ui.painter(), lr.center(), 14.0, Icon::ThumbUp, TEXT_SECONDARY);
        if !post.like_count.is_empty() {
            ui.label(RichText::new(&post.like_count).size(12.0).color(TEXT_SECONDARY));
        }
        let (dr, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        paint_icon(ui.painter(), dr.center(), 14.0, Icon::ThumbDown, TEXT_SECONDARY);
        let (cr, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        paint_icon(ui.painter(), cr.center(), 14.0, Icon::Comment, TEXT_SECONDARY);
        if !post.comment_count.is_empty() {
            ui.label(RichText::new(&post.comment_count).size(12.0).color(TEXT_SECONDARY));
        }
    });
}

fn render_channel_search_results(
    ui: &mut Ui,
    results: &[VideoItem],
    content_w: f32,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    if results.is_empty() {
        ui.label(RichText::new("No matching videos found on this channel.").size(14.0).color(TEXT_SECONDARY));
        return;
    }
    for item in results {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let tex = images.get_or_load_wide(None, item.thumbnail_url.as_deref());
            let resp = draw_thumb(ui, tex.as_ref(), vec2(246.0, 138.0), 10);
            if resp.clicked() {
                intents.push(UiIntent::OpenVideo(item.clone()));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.set_max_width((content_w - 270.0).max(200.0));
                if ui
                    .add(
                        egui::Label::new(RichText::new(&item.title).size(16.0).strong().color(TEXT_PRIMARY))
                            .wrap()
                            .sense(Sense::click()),
                    )
                    .clicked()
                {
                    intents.push(UiIntent::OpenVideo(item.clone()));
                }
                let meta = item.meta_line();
                if !meta.is_empty() {
                    ui.label(RichText::new(meta).size(12.5).color(TEXT_SECONDARY));
                }
                if let Some(ref snip) = item.description_snippet {
                    ui.add(egui::Label::new(RichText::new(snip).size(12.5).color(TEXT_SECONDARY)).wrap());
                }
            });
        });
        ui.add_space(14.0);
    }
}

/// Dedicated 1:1 Desktop YouTube Playlist Page (left summary card + Play all, right numbered track list).
pub fn render_playlist_page(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    if v.playlist_loading {
        render_skeleton_grid(ui);
        return;
    }
    let Some(pl) = v.playlist_data else {
        ui.label(RichText::new("Playlist not found.").size(15.0).color(TEXT_SECONDARY));
        return;
    };

    let avail_w = (ui.available_width() - 14.0).max(560.0);
    let left_w = 360.0_f32.min(avail_w * 0.34);
    let right_w = (avail_w - left_w - 24.0).max(260.0);
    let inner_left_w = (left_w - 36.0).max(220.0);

    ui.horizontal_top(|ui| {
        // Left summary card (explicit top_down layout so cover, title, owner & Play all stack vertically!)
        Frame::new()
            .fill(Color32::from_rgb(26, 26, 30))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    vec2(inner_left_w, 10.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_min_width(inner_left_w);
                        ui.set_max_width(inner_left_w);
                        let tex = v.images.get_or_load_wide(None, pl.thumbnail_url.as_deref());
                        let _ = draw_thumb(ui, tex.as_ref(), vec2(inner_left_w, (inner_left_w * 9.0 / 16.0).round()), 12);
                        ui.add_space(16.0);
                        ui.add(egui::Label::new(RichText::new(&pl.title).size(22.0).strong().color(Color32::WHITE)).wrap());
                        ui.add_space(8.0);
                        if !pl.channel_name.is_empty() {
                            if ui
                                .add(
                                    egui::Label::new(RichText::new(&pl.channel_name).size(14.0).strong().color(TEXT_PRIMARY))
                                        .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                if let Some(ref cid) = pl.channel_id {
                                    intents.push(UiIntent::OpenChannel(cid.clone()));
                                }
                            }
                        }
                        let stats = if pl.stats_text.is_empty() {
                            format!("{} videos", pl.videos.len())
                        } else {
                            pl.stats_text.clone()
                        };
                        ui.label(RichText::new(stats).size(12.5).color(TEXT_SECONDARY));
                        ui.add_space(16.0);
                        let play_btn = egui::Button::new(RichText::new("▶  Play all").size(14.0).strong().color(Color32::from_rgb(15, 15, 15)))
                            .fill(Color32::WHITE)
                            .corner_radius(CornerRadius::same(18))
                            .min_size(vec2(inner_left_w, 38.0));
                        if ui.add(play_btn).clicked() && !pl.videos.is_empty() {
                            intents.push(UiIntent::PlayPlaylist {
                                videos: pl.videos.clone(),
                                start_index: 0,
                            });
                        }
                    },
                );
            });

        ui.add_space(20.0);

        // Right numbered video list (fixed-height rows so items NEVER stretch vertically!)
        ui.allocate_ui_with_layout(
            vec2(right_w, ui.available_height().max(400.0)),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("yt_playlist_items_scroll")
                    .drag_to_scroll(false)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(right_w);
                        for (i, item) in pl.videos.iter().enumerate() {
                            ui.allocate_ui_with_layout(
                                vec2(right_w - 14.0, 96.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    ui.allocate_ui(vec2(26.0, 20.0), |ui| {
                                        ui.label(RichText::new(format!("{}", i + 1)).size(13.0).color(TEXT_SECONDARY));
                                    });
                                    let tex = v.images.get_or_load_wide(None, item.thumbnail_url.as_deref());
                                    let resp = draw_thumb(ui, tex.as_ref(), vec2(160.0, 90.0), 8);
                                    let dur = item.duration_display();
                                    if !dur.is_empty() {
                                        let bw = (dur.len() as f32 * 6.5 + 10.0).max(32.0);
                                        let br = Rect::from_min_max(
                                            pos2(resp.rect.right() - bw - 4.0, resp.rect.bottom() - 20.0),
                                            pos2(resp.rect.right() - 4.0, resp.rect.bottom() - 4.0),
                                        );
                                        ui.painter().rect_filled(br, CornerRadius::same(4), Color32::from_rgba_unmultiplied(0, 0, 0, 215));
                                        ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, &dur, egui::FontId::proportional(10.5), Color32::WHITE);
                                    }
                                    if resp.clicked() {
                                        intents.push(UiIntent::PlayPlaylist {
                                            videos: pl.videos.clone(),
                                            start_index: i,
                                        });
                                    }
                                    let tw = (right_w - 230.0).max(160.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(tw, 86.0),
                                        egui::Layout::top_down(egui::Align::LEFT),
                                        |ui| {
                                            ui.set_min_width(tw);
                                            ui.set_max_width(tw);
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            if ui
                                                .add(
                                                    egui::Label::new(RichText::new(&item.title).size(15.0).strong().color(TEXT_PRIMARY))
                                                        .wrap()
                                                        .sense(Sense::click()),
                                                )
                                                .clicked()
                                            {
                                                intents.push(UiIntent::PlayPlaylist {
                                                    videos: pl.videos.clone(),
                                                    start_index: i,
                                                });
                                            }
                                            let sub = format!(
                                                "{}{}",
                                                item.channel_name,
                                                if !item.meta_line().is_empty() {
                                                    format!("  •  {}", item.meta_line())
                                                } else {
                                                    String::new()
                                                }
                                            );
                                            ui.label(RichText::new(sub).size(12.5).color(TEXT_SECONDARY));
                                        },
                                    );
                                },
                            );
                            ui.add_space(10.0);
                        }
                    });
            },
        );
    });
}

pub fn render_video_grid_page(
    ui: &mut Ui,
    title: &str,
    items: &[VideoItem],
    loading: bool,
    empty_msg: &str,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    if !title.is_empty() {
        ui.label(RichText::new(title).size(24.0).strong().color(TEXT_PRIMARY));
        ui.add_space(14.0);
    }
    ScrollArea::vertical()
        .id_salt(("yt_grid", title))
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
        if loading && items.is_empty() {
            render_skeleton_grid(ui);
            return;
        }
        if items.is_empty() {
            ui.label(RichText::new(empty_msg).size(14.5).color(TEXT_SECONDARY));
            return;
        }
        let avail = (ui.available_width() - 14.0).max(320.0);
        let cols = ((avail / 330.0).floor() as usize).clamp(1, 5);
        let gap = 16.0_f32;
        let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(240.0);
        let card_h = (card_w * 9.0 / 16.0).round() + 112.0;
        let clip = ui.clip_rect();
        for chunk in items.chunks(cols) {
            let row_top = ui.cursor().top();
            if row_top + card_h < clip.top() - 140.0 || row_top > clip.bottom() + 140.0 {
                ui.allocate_space(vec2(avail, card_h));
            } else {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for item in chunk {
                        render_video_card(ui, item, card_w, images, intents);
                    }
                });
            }
            ui.add_space(16.0);
        }
    });
}

/// Exact 1:1 desktop `youtube.com/feed/history` 2-column layout:
/// Left: "Watch history" header + horizontal 246x138 video rows with × remove button.
/// Right: "Search watch history" input, "Clear all watch history", "Pause watch history".
pub fn render_history_page(
    ui: &mut Ui,
    items: &[VideoItem],
    loading: bool,
    paused: bool,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let q_id = egui::Id::new("yt_history_search_q");
    let mut query: String = ui.ctx().data(|d| d.get_temp(q_id)).unwrap_or_default();

    let total_w = (ui.available_width() - 14.0).max(600.0);
    let side_w = if total_w >= 920.0 { 300.0 } else { 0.0 };
    let left_w = if side_w > 0.0 { (total_w - side_w - 36.0).max(420.0) } else { total_w };

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 36.0;
        // Left column: Watch history list
        ui.allocate_ui_with_layout(
            vec2(left_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.label(RichText::new("Watch history").size(32.0).strong().color(TEXT_PRIMARY));
                ui.add_space(16.0);
                ScrollArea::vertical()
                    .id_salt("yt_history_list")
                    .drag_to_scroll(false)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if loading && items.is_empty() {
                            for i in 0..6 {
                                let (r, _) = ui.allocate_exact_size(vec2(left_w.min(820.0), 138.0), Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(12), skeleton_color(ui, i as f32));
                                ui.add_space(14.0);
                            }
                            return;
                        }
                        let q_low = query.trim().to_lowercase();
                        let filtered: Vec<&VideoItem> = items
                            .iter()
                            .filter(|v| {
                                q_low.is_empty()
                                    || v.title.to_lowercase().contains(&q_low)
                                    || v.channel_name.to_lowercase().contains(&q_low)
                            })
                            .collect();
                        if filtered.is_empty() {
                            ui.label(
                                RichText::new(if q_low.is_empty() {
                                    "This list has no videos."
                                } else {
                                    "No matching videos in your watch history."
                                })
                                .size(14.5)
                                .color(TEXT_SECONDARY),
                            );
                            return;
                        }
                        ui.label(RichText::new("Today").size(18.0).strong().color(TEXT_PRIMARY));
                        ui.add_space(14.0);
                        let row_w = left_w.min(840.0);
                        let clip = ui.clip_rect();
                        let row_h = 142.0_f32;
                        for item in filtered {
                            let row_top = ui.cursor().top();
                            if row_top + row_h < clip.top() - 160.0 || row_top > clip.bottom() + 160.0 {
                                ui.allocate_space(vec2(row_w, row_h));
                                ui.add_space(14.0);
                                continue;
                            }
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 16.0;
                                let tex = images.get_or_load_wide(item.local_thumb_path.as_deref(), item.thumbnail_url.as_deref());
                                let tr = draw_thumb(ui, tex.as_ref(), vec2(246.0, 138.0), 10);
                                let p = ui.painter();
                                // Subtle red watched bar along bottom of history thumbnail
                                p.rect_filled(
                                    Rect::from_min_max(pos2(tr.rect.left() + 2.0, tr.rect.bottom() - 3.5), pos2(tr.rect.right() - 2.0, tr.rect.bottom())),
                                    CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 },
                                    YT_RED,
                                );
                                let dur = item.duration_display();
                                if !dur.is_empty() {
                                    let bw = (dur.len() as f32 * 6.5 + 10.0).max(32.0);
                                    let br = Rect::from_min_size(pos2(tr.rect.right() - bw - 6.0, tr.rect.bottom() - 24.0), vec2(bw, 18.0));
                                    p.rect_filled(br, CornerRadius::same(4), Color32::from_rgba_unmultiplied(0, 0, 0, 205));
                                    p.text(br.center(), egui::Align2::CENTER_CENTER, &dur, egui::FontId::proportional(11.0), Color32::WHITE);
                                }
                                if tr.clicked() {
                                    intents.push(UiIntent::OpenVideo(item.clone()));
                                }

                                let text_w = (row_w - 266.0).max(160.0);
                                ui.allocate_ui_with_layout(
                                    vec2(text_w, 138.0),
                                    egui::Layout::top_down(egui::Align::LEFT),
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            let title_w = (text_w - 64.0).max(100.0);
                                            ui.allocate_ui_with_layout(
                                                vec2(title_w, 42.0),
                                                egui::Layout::top_down(egui::Align::LEFT),
                                                |ui| {
                                                    ui.set_min_width(title_w);
                                                    ui.set_max_width(title_w);
                                                    if ui
                                                        .add(egui::Label::new(RichText::new(clamp_two_lines(&item.title, 78)).size(16.0).color(TEXT_PRIMARY)).wrap().sense(Sense::click()))
                                                        .clicked()
                                                    {
                                                        intents.push(UiIntent::OpenVideo(item.clone()));
                                                    }
                                                },
                                            );
                                            if icon_button(ui, Icon::Close, 14.0, 28.0, TEXT_SECONDARY, Color32::WHITE, "Remove from watch history")
                                                .clicked()
                                            {
                                                intents.push(UiIntent::RemoveFromHistory(item.video_id.clone()));
                                            }
                                            let more = icon_button(ui, Icon::MoreVert, 14.0, 28.0, TEXT_SECONDARY, Color32::WHITE, "More actions");
                                            more.context_menu(|ui| {
                                                if ui.button("Save to Watch later").clicked() {
                                                    intents.push(UiIntent::ToggleWatchLater(item.clone()));
                                                    ui.close_menu();
                                                }
                                                if ui.button("Download offline").clicked() {
                                                    intents.push(UiIntent::DownloadVideo(item.clone()));
                                                    ui.close_menu();
                                                }
                                                if ui.button("Share").clicked() {
                                                    intents.push(UiIntent::OpenShareModal(item.clone()));
                                                    ui.close_menu();
                                                }
                                            });
                                        });
                                        ui.add_space(4.0);
                                        let meta = if let Some(ref vc) = item.view_count_text {
                                            format!("{}  •  {}", item.channel_name, vc)
                                        } else {
                                            item.channel_name.clone()
                                        };
                                        if ui
                                            .add(egui::Label::new(RichText::new(meta).size(12.5).color(TEXT_SECONDARY)).sense(Sense::click()))
                                            .clicked()
                                        {
                                            if let Some(ref cid) = item.channel_id {
                                                intents.push(UiIntent::OpenChannel(cid.clone()));
                                            }
                                        }
                                        if let Some(ref snip) = item.description_snippet {
                                            ui.add_space(8.0);
                                            ui.add(egui::Label::new(RichText::new(clamp_two_lines(snip, 120)).size(12.0).color(TEXT_SECONDARY)).wrap());
                                        }
                                    },
                                );
                            });
                            ui.add_space(14.0);
                        }
                    });
            },
        );

        // Right sticky control panel (exact youtube.com/feed/history!)
        if side_w > 0.0 {
            ui.allocate_ui_with_layout(
                vec2(side_w, ui.available_height()),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.add_space(54.0);
                    // Search watch history underlined input
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        paint_icon(ui.painter(), ir.center(), 15.0, Icon::Search, TEXT_SECONDARY);
                        ui.add(
                            egui::TextEdit::singleline(&mut query)
                                .hint_text("Search watch history")
                                .frame(false)
                                .desired_width(side_w - 36.0),
                        );
                    });
                    let sep_r = ui.available_rect_before_wrap();
                    ui.painter().line_segment(
                        [pos2(sep_r.left(), sep_r.top() + 2.0), pos2(sep_r.left() + side_w - 12.0, sep_r.top() + 2.0)],
                        Stroke::new(1.0_f32, Color32::from_rgb(90, 90, 90)),
                    );
                    ui.add_space(22.0);

                    let clear_btn = egui::Button::new(RichText::new("Clear all watch history").size(14.0).color(TEXT_PRIMARY))
                        .fill(Color32::TRANSPARENT)
                        .corner_radius(CornerRadius::same(18))
                        .min_size(vec2(side_w - 20.0, 38.0));
                    if ui.add(clear_btn).clicked() {
                        intents.push(UiIntent::ClearWatchHistory);
                    }
                    ui.add_space(6.0);
                    let pause_lbl = if paused { "Turn on watch history" } else { "Pause watch history" };
                    let pause_btn = egui::Button::new(RichText::new(pause_lbl).size(14.0).color(TEXT_PRIMARY))
                        .fill(Color32::TRANSPARENT)
                        .corner_radius(CornerRadius::same(18))
                        .min_size(vec2(side_w - 20.0, 38.0));
                    if ui.add(pause_btn).clicked() {
                        intents.push(UiIntent::ToggleWatchHistoryPaused);
                    }
                },
            );
        }
    });

    ui.ctx().data_mut(|d| {
        d.insert_temp(q_id, query);
    });
}

/// Exact 1:1 desktop `youtube.com/playlist?list=WL` (Watch later) & `list=LL` (Liked videos)
/// 2-column layout: Left sticky gradient hero card with Play All & Shuffle + Right numbered tracklist!
pub fn render_playlist_collection_page(
    ui: &mut Ui,
    title: &str,
    owner_name: &str,
    items: &[VideoItem],
    loading: bool,
    empty_msg: &str,
    is_watch_later: bool,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let filter_id = egui::Id::new(("yt_pl_col_filter", title));
    let mut filter_idx: usize = ui.ctx().data(|d| d.get_temp(filter_id)).unwrap_or(0);

    let total_w = (ui.available_width() - 14.0).max(600.0);
    let left_w = 340.0_f32.min(total_w * 0.34).max(260.0);
    let right_w = (total_w - left_w - 24.0).max(320.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        // Left sticky vertical gradient playlist hero card (1:1 with youtube.com!)
        ui.allocate_ui_with_layout(
            vec2(left_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(Color32::from_rgb(38, 34, 46))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(22))
                    .show(ui, |ui| {
                        let cov_w = (left_w - 44.0).max(200.0);
                        ui.set_width(cov_w);
                        ui.set_min_height((ui.available_height() - 48.0).max(400.0));
                        let cov_h = (cov_w * 9.0 / 16.0).round();
                        let hero_thumb = items.first().and_then(|v| v.thumbnail_url.as_deref());
                        let tex = images.get_or_load_wide(None, hero_thumb);
                        let tr = draw_thumb(ui, tex.as_ref(), vec2(cov_w, cov_h), 12);
                        if tr.clicked() && !items.is_empty() {
                            intents.push(UiIntent::PlayPlaylist {
                                videos: items.to_vec(),
                                start_index: 0,
                            });
                        }
                        ui.add_space(16.0);
                        ui.label(RichText::new(title).size(26.0).strong().color(Color32::WHITE));
                        ui.add_space(10.0);
                        ui.label(RichText::new(owner_name).size(13.5).strong().color(Color32::WHITE));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("{} videos  •  No views  •  Updated today", items.len()))
                                .size(12.0)
                                .color(Color32::from_rgb(200, 200, 210)),
                        );
                        ui.add_space(18.0);
                        let btn_w = (cov_w - 10.0) * 0.5;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let play_btn = egui::Button::new(RichText::new("▶  Play all").size(13.5).strong().color(Color32::BLACK))
                                .fill(Color32::WHITE)
                                .corner_radius(CornerRadius::same(18))
                                .min_size(vec2(btn_w, 36.0));
                            if ui.add_enabled(!items.is_empty(), play_btn).clicked() {
                                intents.push(UiIntent::PlayPlaylist {
                                    videos: items.to_vec(),
                                    start_index: 0,
                                });
                            }
                            let shuf_btn = egui::Button::new(RichText::new("Shuffle").size(13.5).strong().color(Color32::WHITE))
                                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 28))
                                .corner_radius(CornerRadius::same(18))
                                .min_size(vec2(btn_w, 36.0));
                            if ui.add_enabled(!items.is_empty(), shuf_btn).clicked() {
                                let mut sh = items.to_vec();
                                let n = sh.len();
                                let seed = ui.ctx().input(|i| (i.time * 1000.0) as usize);
                                for i in (1..n).rev() {
                                    let j = (seed.wrapping_mul(31).wrapping_add(i * 17)) % (i + 1);
                                    sh.swap(i, j);
                                }
                                intents.push(UiIntent::PlayPlaylist {
                                    videos: sh,
                                    start_index: 0,
                                });
                            }
                        });
                    });
            },
        );

        // Right column: Filter chips (All / Videos / Shorts) + numbered horizontal rows
        ui.allocate_ui_with_layout(
            vec2(right_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (ci, lbl) in ["All", "Videos", "Shorts"].iter().enumerate() {
                        let sel = filter_idx == ci;
                        let btn = egui::Button::new(
                            RichText::new(*lbl)
                                .size(13.0)
                                .strong()
                                .color(if sel { Color32::BLACK } else { TEXT_PRIMARY }),
                        )
                        .fill(if sel { Color32::WHITE } else { BG_CHIP })
                        .corner_radius(CornerRadius::same(8))
                        .min_size(vec2(0.0, 32.0));
                        if ui.add(btn).clicked() {
                            filter_idx = ci;
                        }
                    }
                });
                ui.add_space(12.0);
                ScrollArea::vertical()
                    .id_salt(("yt_pl_col_scroll", title))
                    .drag_to_scroll(false)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if loading && items.is_empty() {
                            for i in 0..8 {
                                let (r, _) = ui.allocate_exact_size(vec2(right_w, 94.0), Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(10), skeleton_color(ui, i as f32));
                                ui.add_space(8.0);
                            }
                            return;
                        }
                        let filtered: Vec<(usize, &VideoItem)> = items
                            .iter()
                            .enumerate()
                            .filter(|(_, v)| match filter_idx {
                                1 => !v.is_short,
                                2 => v.is_short,
                                _ => true,
                            })
                            .collect();
                        if filtered.is_empty() {
                            ui.label(RichText::new(empty_msg).size(14.5).color(TEXT_SECONDARY));
                            return;
                        }
                        let clip = ui.clip_rect();
                        for (orig_idx, item) in filtered {
                            let row_top = ui.cursor().top();
                            if row_top + 100.0 < clip.top() - 140.0 || row_top > clip.bottom() + 140.0 {
                                ui.allocate_space(vec2(right_w, 100.0));
                                continue;
                            }
                            Frame::new()
                                .fill(Color32::TRANSPARENT)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(6, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        ui.allocate_ui(vec2(26.0, 90.0), |ui| {
                                            ui.centered_and_justified(|ui| {
                                                ui.label(RichText::new(format!("{}", orig_idx + 1)).size(13.0).color(TEXT_SECONDARY));
                                            });
                                        });
                                        let tex = images.get_or_load_wide(item.local_thumb_path.as_deref(), item.thumbnail_url.as_deref());
                                        let tr = draw_thumb(ui, tex.as_ref(), vec2(160.0, 90.0), 8);
                                        let dur = item.duration_display();
                                        if !dur.is_empty() {
                                            let bw = (dur.len() as f32 * 6.2 + 8.0).max(30.0);
                                            let br = Rect::from_min_size(pos2(tr.rect.right() - bw - 5.0, tr.rect.bottom() - 21.0), vec2(bw, 16.0));
                                            ui.painter().rect_filled(br, CornerRadius::same(4), Color32::from_rgba_unmultiplied(0, 0, 0, 205));
                                            ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, &dur, egui::FontId::proportional(10.5), Color32::WHITE);
                                        }
                                        if tr.clicked() {
                                            intents.push(UiIntent::PlayPlaylist {
                                                videos: items.to_vec(),
                                                start_index: orig_idx,
                                            });
                                        }
                                        let tw = (right_w - 252.0).max(160.0);
                                        ui.allocate_ui_with_layout(
                                            vec2(tw, 90.0),
                                            egui::Layout::top_down(egui::Align::LEFT),
                                            |ui| {
                                                ui.set_min_width(tw);
                                                ui.set_max_width(tw);
                                                ui.add_space(4.0);
                                                if ui
                                                    .add(egui::Label::new(RichText::new(clamp_two_lines(&item.title, 76)).size(14.5).strong().color(TEXT_PRIMARY)).wrap().sense(Sense::click()))
                                                    .clicked()
                                                {
                                                    intents.push(UiIntent::PlayPlaylist {
                                                        videos: items.to_vec(),
                                                        start_index: orig_idx,
                                                    });
                                                }
                                                ui.add_space(4.0);
                                                let meta = format!(
                                                    "{}{}",
                                                    item.channel_name,
                                                    if !item.meta_line().is_empty() {
                                                        format!("  •  {}", item.meta_line())
                                                    } else {
                                                        String::new()
                                                    }
                                                );
                                                ui.label(RichText::new(meta).size(12.5).color(TEXT_SECONDARY));
                                            },
                                        );
                                        let more = icon_button(ui, Icon::MoreVert, 14.0, 28.0, TEXT_SECONDARY, Color32::WHITE, "More actions");
                                        more.context_menu(|ui| {
                                            if is_watch_later {
                                                if ui.button("Remove from Watch later").clicked() {
                                                    intents.push(UiIntent::ToggleWatchLater(item.clone()));
                                                    ui.close_menu();
                                                }
                                            } else if ui.button("Save to Watch later").clicked() {
                                                intents.push(UiIntent::ToggleWatchLater(item.clone()));
                                                ui.close_menu();
                                            }
                                            if ui.button("Download offline").clicked() {
                                                intents.push(UiIntent::DownloadVideo(item.clone()));
                                                ui.close_menu();
                                            }
                                            if ui.button("Share").clicked() {
                                                intents.push(UiIntent::OpenShareModal(item.clone()));
                                                ui.close_menu();
                                            }
                                        });
                                    });
                                });
                        }
                    });
            },
        );
    });

    ui.ctx().data_mut(|d| d.insert_temp(filter_id, filter_idx));
}

/// Exact 1:1 desktop `youtube.com/feed/subscriptions` ("Latest" header + Grid/List toggle!).
pub fn render_subscriptions_page(
    ui: &mut Ui,
    items: &[VideoItem],
    loading: bool,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let list_mode_id = egui::Id::new("yt_subs_list_mode");
    let mut list_mode: bool = ui.ctx().data(|d| d.get_temp(list_mode_id)).unwrap_or(false);

    ui.horizontal(|ui| {
        ui.label(RichText::new("Latest").size(20.0).strong().color(TEXT_PRIMARY));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let list_btn = egui::Button::new(RichText::new("List").size(12.5).color(if list_mode { Color32::BLACK } else { TEXT_PRIMARY }))
                .fill(if list_mode { Color32::WHITE } else { BG_CHIP })
                .corner_radius(CornerRadius::same(8));
            if ui.add(list_btn).clicked() { list_mode = true; }
            let grid_btn = egui::Button::new(RichText::new("Grid").size(12.5).color(if !list_mode { Color32::BLACK } else { TEXT_PRIMARY }))
                .fill(if !list_mode { Color32::WHITE } else { BG_CHIP })
                .corner_radius(CornerRadius::same(8));
            if ui.add(grid_btn).clicked() { list_mode = false; }
        });
    });
    ui.add_space(14.0);

    ScrollArea::vertical()
        .id_salt("yt_subs_scroll")
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if loading && items.is_empty() {
                render_skeleton_grid(ui);
                return;
            }
            if items.is_empty() {
                ui.label(RichText::new("Sign in to see videos from your subscriptions.").size(14.5).color(TEXT_SECONDARY));
                return;
            }
            let avail = (ui.available_width() - 14.0).max(320.0);
            let clip = ui.clip_rect();
            if list_mode {
                let row_w = avail.min(900.0);
                for item in items {
                    let row_top = ui.cursor().top();
                    if row_top + 148.0 < clip.top() - 160.0 || row_top > clip.bottom() + 160.0 {
                        ui.allocate_space(vec2(row_w, 148.0));
                        continue;
                    }
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        let tex = images.get_or_load_wide(item.local_thumb_path.as_deref(), item.thumbnail_url.as_deref());
                        if draw_thumb(ui, tex.as_ref(), vec2(246.0, 138.0), 10).clicked() {
                            intents.push(UiIntent::OpenVideo(item.clone()));
                        }
                        let tw = (row_w - 266.0).max(160.0);
                        ui.allocate_ui_with_layout(vec2(tw, 138.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                            if ui.add(egui::Label::new(RichText::new(clamp_two_lines(&item.title, 82)).size(16.0).strong().color(TEXT_PRIMARY)).wrap().sense(Sense::click())).clicked() {
                                intents.push(UiIntent::OpenVideo(item.clone()));
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("{}  •  {}", item.channel_name, item.meta_line())).size(12.5).color(TEXT_SECONDARY));
                            if let Some(ref snip) = item.description_snippet {
                                ui.add_space(8.0);
                                ui.add(egui::Label::new(RichText::new(clamp_two_lines(snip, 120)).size(12.0).color(TEXT_SECONDARY)).wrap());
                            }
                        });
                    });
                    ui.add_space(12.0);
                }
            } else {
                let cols = ((avail / 330.0).floor() as usize).clamp(1, 5);
                let gap = 16.0_f32;
                let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(240.0);
                let card_h = (card_w * 9.0 / 16.0).round() + 112.0;
                for chunk in items.chunks(cols) {
                    let row_top = ui.cursor().top();
                    if row_top + card_h < clip.top() - 140.0 || row_top > clip.bottom() + 140.0 {
                        ui.allocate_space(vec2(avail, card_h));
                    } else {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for item in chunk {
                                render_video_card(ui, item, card_w, images, intents);
                            }
                        });
                    }
                    ui.add_space(16.0);
                }
            }
        });

    ui.ctx().data_mut(|d| d.insert_temp(list_mode_id, list_mode));
}

/// Exact desktop YouTube Explore header + layout for Trending, Gaming, and Music!
pub fn render_explore_page(
    ui: &mut Ui,
    title: &str,
    icon: Icon,
    items: &[VideoItem],
    loading: bool,
    empty_msg: &str,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let (badge_r, _) = ui.allocate_exact_size(vec2(58.0, 58.0), Sense::hover());
        let bg = match icon {
            Icon::Trending => YT_RED,
            Icon::Gaming => Color32::from_rgb(204, 0, 50),
            _ => Color32::from_rgb(220, 0, 45),
        };
        ui.painter().circle_filled(badge_r.center(), 29.0, bg);
        paint_icon(ui.painter(), badge_r.center(), 26.0, icon, Color32::WHITE);
        ui.label(RichText::new(title).size(32.0).strong().color(TEXT_PRIMARY));
    });
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(14.0);
    render_video_grid_page(ui, "", items, loading, empty_msg, images, intents);
}

pub fn render_downloads(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    let items = v.offline.videos();
    let active = v.offline.active_downloads();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Downloads").size(24.0).strong().color(TEXT_PRIMARY));
        ui.add_space(12.0);
        ui.label(
            RichText::new(format!(
                "{} videos · {}",
                items.len(),
                format_bytes(v.offline.total_bytes())
            ))
            .size(13.5)
            .color(TEXT_SECONDARY),
        );
    });
    ui.add_space(14.0);

    ScrollArea::vertical()
        .id_salt("yt_downloads_scroll")
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
        if !active.is_empty() {
            ui.label(RichText::new("Active downloads").size(15.0).strong().color(TEXT_PRIMARY));
            ui.add_space(8.0);
            for (item, status) in &active {
                Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(54, 54, 54)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let tex = v.images.get_or_load_wide(None, item.thumbnail_url.as_deref());
                            let _ = draw_thumb(ui, tex.as_ref(), vec2(128.0, 72.0), 8);
                            ui.add_space(12.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&item.title).size(14.5).strong().color(TEXT_PRIMARY));
                                ui.label(RichText::new(&item.channel_name).size(12.5).color(TEXT_SECONDARY));
                                ui.add_space(6.0);
                                match status {
                                    DownloadStatus::Queued => {
                                        ui.label(RichText::new("Queued...").size(12.0).color(GREEN_OK));
                                    }
                                    DownloadStatus::Downloading { downloaded, total } => {
                                        let frac = total
                                            .filter(|&t| t > 0)
                                            .map(|t| (*downloaded as f32 / t as f32).clamp(0.0, 1.0))
                                            .unwrap_or(0.35);
                                        let bar_w = (ui.available_width() - 24.0).clamp(160.0, 420.0);
                                        let (br, _) = ui.allocate_exact_size(vec2(bar_w, 6.0), Sense::hover());
                                        ui.painter().rect_filled(br, CornerRadius::same(3), Color32::from_rgb(56, 56, 56));
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(br.min, vec2(bar_w * frac, 6.0)),
                                            CornerRadius::same(3),
                                            GREEN_OK,
                                        );
                                        let txt = if let Some(t) = total {
                                            format!(
                                                "{:.0}% · {} / {}",
                                                frac * 100.0,
                                                format_bytes(*downloaded),
                                                format_bytes(*t)
                                            )
                                        } else {
                                            format!("Downloading · {}", format_bytes(*downloaded))
                                        };
                                        ui.label(RichText::new(txt).size(11.5).color(GREEN_OK));
                                    }
                                    DownloadStatus::Failed(err) => {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(format!("Failed: {err}")).size(12.0).color(YT_RED));
                                            if yt_pill_btn(ui, "Retry").clicked() {
                                                intents.push(UiIntent::DownloadVideo(item.clone()));
                                            }
                                        });
                                    }
                                    DownloadStatus::Completed => {}
                                }
                            });
                        });
                    });
                ui.add_space(10.0);
            }
            ui.add_space(10.0);
        }

        if items.is_empty() && active.is_empty() {
            ui.label(RichText::new("No offline videos downloaded yet. Click Download on any video to watch offline.").size(14.5).color(TEXT_SECONDARY));
            return;
        }
        for item in &items {
            Frame::new()
                .fill(BG_SURFACE)
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let tex = v.images.get_or_load_wide(item.local_thumb_path.as_deref(), item.thumbnail_url.as_deref());
                        if draw_thumb(ui, tex.as_ref(), vec2(160.0, 90.0), 8).clicked() {
                            intents.push(UiIntent::OpenVideo(item.clone()));
                        }
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            if ui
                                .add(egui::Label::new(RichText::new(&item.title).size(15.0).strong().color(TEXT_PRIMARY)).sense(Sense::click()))
                                .clicked()
                            {
                                intents.push(UiIntent::OpenVideo(item.clone()));
                            }
                            ui.label(RichText::new(&item.channel_name).size(13.0).color(TEXT_SECONDARY));
                            if let Some(sz) = item.file_size_bytes {
                                ui.label(RichText::new(format!("Offline · {}", format_bytes(sz))).size(12.0).color(GREEN_ACTIVE));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, Icon::Trash, 16.0, 34.0, TEXT_SECONDARY, YT_RED, "Delete download").clicked() {
                                intents.push(UiIntent::DeleteDownload(item.video_id.clone()));
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }
    });
}

pub fn render_settings(ui: &mut Ui, v: &mut ViewCtx<'_>, intents: &mut Vec<UiIntent>) {
    ui.label(RichText::new("Settings").size(24.0).strong().color(TEXT_PRIMARY));
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        for (tab, label) in [
            (SettingsTab::HardwareGaming, "Hardware & Gaming"),
            (SettingsTab::VideoUpscaling, "Video, VSR & HDR"),
            (SettingsTab::Pip, "Picture-in-Picture"),
            (SettingsTab::Account, "Account"),
            (SettingsTab::Keybinds, "Keybinds"),
        ] {
            let sel = *v.settings_tab == tab;
            let btn = egui::Button::new(
                RichText::new(label)
                    .size(13.0)
                    .strong()
                    .color(if sel { Color32::BLACK } else { TEXT_PRIMARY }),
            )
            .fill(if sel { TEXT_PRIMARY } else { BG_CHIP })
            .corner_radius(CornerRadius::same(16))
            .min_size(vec2(0.0, 32.0));
            if ui.add(btn).clicked() {
                *v.settings_tab = tab;
            }
        }
    });
    ui.add_space(14.0);

    ScrollArea::vertical()
        .id_salt("yt_settings_scroll")
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
        match *v.settings_tab {
            SettingsTab::HardwareGaming => {
                Frame::new().fill(BG_SURFACE).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).show(ui, |ui| {
                    ui.label(RichText::new("Detected System Topology").size(16.5).strong());
                    ui.add_space(6.0);
                    ui.label(RichText::new(v.hw.summary_line()).size(13.5).color(GREEN_OK));
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("Active Decode Plan: {}", v.active_plan.reason)).size(13.0).color(TEXT_SECONDARY));
                    ui.label(
                        RichText::new(format!(
                            "Gaming Detector: {}",
                            if v.is_gaming { "GAME ACTIVE (FPS-Protection Engaged!)" } else { "No fullscreen game detected" }
                        ))
                        .size(13.0)
                        .color(if v.is_gaming { GREEN_ACTIVE } else { TEXT_SECONDARY }),
                    );

                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(10.0);

                    if ui.checkbox(&mut v.settings.gaming_auto_optimize, "Auto-switch decode mode while gaming (offloads to iGPU / skips heavy dGPU shaders to keep 100% game FPS)").changed() {
                        intents.push(UiIntent::HardwarePlanChanged);
                    }
                    if ui.checkbox(&mut v.settings.pin_efficiency_cores, "Pin background, UI, and network threads to Intel E-cores / AMD non-X3D CCD").changed() {
                        intents.push(UiIntent::SettingsChanged);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Decode mode:");
                        egui::ComboBox::from_id_salt("yt_decode_mode")
                            .selected_text(v.settings.decode_mode.label())
                            .show_ui(ui, |ui| {
                                for m in [
                                    DecodeMode::AutoGamingAware,
                                    DecodeMode::PreferIgpu,
                                    DecodeMode::PreferDgpu,
                                    DecodeMode::CpuEfficiency,
                                ] {
                                    if ui.selectable_value(&mut v.settings.decode_mode, m, m.label()).changed() {
                                        intents.push(UiIntent::HardwarePlanChanged);
                                    }
                                }
                            });
                    });
                });
            }
            SettingsTab::VideoUpscaling => {
                Frame::new().fill(BG_SURFACE).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).show(ui, |ui| {
                    ui.label(RichText::new("Video Quality, Codecs, NVIDIA VSR & HDR").size(16.5).strong());
                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        ui.label("Default quality:");
                        egui::ComboBox::from_id_salt("yt_set_vq")
                            .selected_text(v.settings.video_quality.label())
                            .show_ui(ui, |ui| {
                                if ui.selectable_value(&mut v.settings.video_quality, VideoQuality::Auto, VideoQuality::Auto.label()).changed() {
                                    intents.push(UiIntent::SetVideoQuality(VideoQuality::Auto));
                                }
                                for &q in VideoQuality::ALL_MANUAL {
                                    if ui.selectable_value(&mut v.settings.video_quality, q, q.label()).changed() {
                                        intents.push(UiIntent::SetVideoQuality(q));
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("Codec preference:");
                        egui::ComboBox::from_id_salt("yt_set_codec")
                            .selected_text(v.settings.codec_preference.label())
                            .show_ui(ui, |ui| {
                                for c in [
                                    CodecPreference::AutoEfficient,
                                    CodecPreference::PreferAv1,
                                    CodecPreference::PreferVp9,
                                    CodecPreference::PreferH264,
                                ] {
                                    if ui.selectable_value(&mut v.settings.codec_preference, c, c.label()).changed() {
                                        intents.push(UiIntent::SetCodecPref(c));
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("Video Upscaling:");
                        egui::ComboBox::from_id_salt("yt_set_upscale")
                            .selected_text(v.settings.upscale_mode.label())
                            .show_ui(ui, |ui| {
                                for m in [
                                    UpscaleMode::Auto,
                                    UpscaleMode::NvidiaVsr,
                                    UpscaleMode::IntelVsr,
                                    UpscaleMode::FidelityFxCas,
                                    UpscaleMode::SharpLanczos,
                                    UpscaleMode::Off,
                                ] {
                                    if ui.selectable_value(&mut v.settings.upscale_mode, m, m.label()).changed() {
                                        intents.push(UiIntent::SetUpscaleMode(m));
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("NVIDIA VSR quality level (1-4):");
                        if ui.add(egui::Slider::new(&mut v.settings.vsr_strength, 1..=4)).changed() {
                            intents.push(UiIntent::SettingsChanged);
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label("FidelityFX CAS sharpness:");
                        if ui.add(egui::Slider::new(&mut v.settings.cas_sharpness, 0.0..=1.0)).changed() {
                            intents.push(UiIntent::SettingsChanged);
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label("HDR Mode:");
                        egui::ComboBox::from_id_salt("yt_set_hdr")
                            .selected_text(v.settings.hdr_mode.label())
                            .show_ui(ui, |ui| {
                                for h in [HdrMode::Auto, HdrMode::NvidiaRtxHdr, HdrMode::Hdr10ToneMap, HdrMode::Off] {
                                    if ui.selectable_value(&mut v.settings.hdr_mode, h, h.label()).changed() {
                                        intents.push(UiIntent::SetHdrMode(h));
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("Audio quality:");
                        egui::ComboBox::from_id_salt("yt_set_aq")
                            .selected_text(v.settings.audio_quality.label())
                            .show_ui(ui, |ui| {
                                for a in [AudioQuality::High, AudioQuality::Medium, AudioQuality::Low] {
                                    if ui.selectable_value(&mut v.settings.audio_quality, a, a.label()).changed() {
                                        intents.push(UiIntent::SettingsChanged);
                                    }
                                }
                            });
                    });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Downloads folder:");
                        ui.add_sized([340.0, 28.0], egui::TextEdit::singleline(v.download_dir_draft));
                        if ui.button("Apply").clicked() {
                            intents.push(UiIntent::ApplyDownloadDir(v.download_dir_draft.clone()));
                        }
                        if ui.button("Open").clicked() {
                            open_in_shell(&v.settings.download_dir.to_string_lossy());
                        }
                    });
                });
            }
            SettingsTab::Pip => {
                Frame::new().fill(BG_SURFACE).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).show(ui, |ui| {
                    ui.label(RichText::new("Picture-in-Picture (Gaming-Safe PiP)").size(16.5).strong());
                    ui.add_space(8.0);
                    if ui.checkbox(&mut v.settings.pip.auto_res_by_pip_size, "Auto-select resolution based on PiP window size relative to display size").changed() {
                        intents.push(UiIntent::PipSettingsChanged);
                    }
                    if ui.checkbox(&mut v.settings.pip.click_through_ghost, "Click-Through Ghost Mode (Alt+G) — mouse clicks pass straight through PiP to your game").changed() {
                        intents.push(UiIntent::TogglePipGhost);
                    }
                    if ui.checkbox(&mut v.settings.pip.auto_dodge_cursor, "Auto-Dodge cursor in Ghost Mode (hops to opposite corner if mouse approaches)").changed() {
                        intents.push(UiIntent::PipSettingsChanged);
                    }
                    if ui.checkbox(&mut v.settings.pip.magnetic_snap, "Magnetic screen-edge & corner snapping").changed() {
                        intents.push(UiIntent::PipSettingsChanged);
                    }
                    if ui.checkbox(&mut v.settings.pip.auto_enter_pip_on_minimize, "Automatically pop out PiP when minimizing while watching").changed() {
                        intents.push(UiIntent::PipSettingsChanged);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("PiP Opacity:");
                        if ui.add(egui::Slider::new(&mut v.settings.pip.opacity, 0.25..=1.0)).changed() {
                            intents.push(UiIntent::PipSettingsChanged);
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Size presets:");
                        for (lbl, pw, ph) in [
                            ("Tiny 320×180", 320, 180),
                            ("Compact 480×270", 480, 270),
                            ("Medium 640×360", 640, 360),
                            ("Large 854×480", 854, 480),
                        ] {
                            if yt_pill_btn(ui, lbl).clicked() {
                                intents.push(UiIntent::SetPipPreset(pw, ph));
                            }
                        }
                    });
                });
            }
            SettingsTab::Account => {
                Frame::new().fill(BG_SURFACE).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).show(ui, |ui| {
                    ui.label(RichText::new("YouTube Account").size(16.5).strong());
                    ui.add_space(8.0);
                    if let Some(ref acct) = v.settings.account_info {
                        ui.horizontal(|ui| {
                            let av = v.images.get_or_load(None, acct.avatar_url.as_deref());
                            let _ = draw_avatar_circle(ui, av.as_ref(), 48.0, &acct.name);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&acct.name).size(15.5).strong());
                                if let Some(ref h) = acct.handle {
                                    ui.label(RichText::new(h).color(TEXT_SECONDARY));
                                }
                            });
                            if yt_pill_btn(ui, "Sign out").clicked() {
                                intents.push(UiIntent::SignOut);
                            }
                        });
                    } else if v.auth_busy {
                        ui.horizontal(|ui| {
                            ui.label("Waiting for Google Sign-In window...");
                            if yt_pill_btn(ui, "Cancel").clicked() {
                                intents.push(UiIntent::CancelGoogleSignIn);
                            }
                        });
                    } else {
                        let btn = egui::Button::new(RichText::new("Sign in with Google").size(14.0).strong().color(Color32::BLACK))
                            .fill(TEXT_PRIMARY)
                            .corner_radius(CornerRadius::same(18))
                            .min_size(vec2(170.0, 38.0));
                        if ui.add(btn).clicked() {
                            intents.push(UiIntent::StartGoogleSignIn);
                        }
                    }
                    if let Some((ok, msg)) = v.auth_status {
                        ui.add_space(8.0);
                        ui.label(RichText::new(msg).color(if *ok { GREEN_ACTIVE } else { YT_RED }));
                    }
                });
            }
            SettingsTab::Keybinds => {
                Frame::new().fill(BG_SURFACE).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Global Media & PiP Keybinds").size(16.5).strong());
                        if ui.checkbox(&mut v.settings.global_keybinds_enabled, "Enabled").changed() {
                            intents.push(UiIntent::HotkeysChanged);
                        }
                        if yt_pill_btn(ui, "Reset defaults").clicked() {
                            intents.push(UiIntent::ResetDefaultKeybinds);
                        }
                    });
                    ui.add_space(10.0);
                    for &action in KeybindAction::ALL {
                        let entry = v.settings.keybinds.get(&action).cloned();
                        let cur_txt = if v.recording_keybind == Some(action) {
                            "Press key combo... (Esc cancels)".to_string()
                        } else {
                            entry
                                .as_ref()
                                .and_then(|e| e.combo.as_ref().map(|c| c.display()))
                                .unwrap_or_else(|| "Unbound".to_string())
                        };
                        ui.horizontal(|ui| {
                            ui.allocate_ui(vec2(260.0, 28.0), |ui| {
                                ui.label(RichText::new(action.label()).size(13.5));
                            });
                            if ui.button(&cur_txt).clicked() {
                                if v.recording_keybind == Some(action) {
                                    intents.push(UiIntent::CancelRecordingKeybind);
                                } else {
                                    intents.push(UiIntent::StartRecordingKeybind(action));
                                }
                            }
                            if ui.small_button("Clear").clicked() {
                                intents.push(UiIntent::ClearKeybind(action));
                            }
                            if let Some(err) = v.hotkey_report.conflicts.iter().find(|(a, _)| *a == action) {
                                ui.label(RichText::new(&err.1).size(11.5).color(YT_RED));
                            }
                        });
                    }
                });
            }
        }
    });
}

fn yt_pill_btn(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).strong().color(TEXT_PRIMARY))
            .fill(BG_CHIP)
            .corner_radius(CornerRadius::same(18))
            .min_size(vec2(0.0, 36.0)),
    )
}

fn yt_icon_pill_btn(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let w = (label.len() as f32 * 7.4 + 44.0).max(76.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let fill = if active {
        Color32::from_rgb(46, 46, 46)
    } else if resp.hovered() {
        BG_CHIP_HOVER
    } else {
        BG_CHIP
    };
    ui.painter().rect_filled(r, CornerRadius::same(18), fill);
    let fg = if active { GREEN_ACTIVE } else { TEXT_PRIMARY };
    paint_icon(ui.painter(), pos2(r.left() + 19.0, r.center().y), 15.5, icon, fg);
    ui.painter().text(
        pos2(r.left() + 34.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        fg,
    );
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

fn render_skeleton_row(ui: &mut Ui, cols: usize, cw: f32, gap: f32) {
    let ch = (cw * 9.0 / 16.0).round();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for col in 0..cols {
            let phase = col as f32 * 0.5;
            ui.vertical(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(cw, ch), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(12), skeleton_color(ui, phase));
                ui.add_space(10.0);
                let (t1, _) = ui.allocate_exact_size(vec2(cw * 0.82, 14.0), Sense::hover());
                ui.painter().rect_filled(t1, CornerRadius::same(4), skeleton_color(ui, phase + 0.4));
                ui.add_space(6.0);
                let (t2, _) = ui.allocate_exact_size(vec2(cw * 0.52, 12.0), Sense::hover());
                ui.painter().rect_filled(t2, CornerRadius::same(4), skeleton_color(ui, phase + 0.8));
            });
        }
    });
}

fn render_skeleton_grid(ui: &mut Ui) {
    let avail = ui.available_width().max(320.0);
    let cols = ((avail / 345.0).floor() as usize).clamp(1, 4);
    let gap = 16.0_f32;
    let cw = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(220.0);
    for _ in 0..3 {
        render_skeleton_row(ui, cols, cw, gap);
        ui.add_space(22.0);
    }
}

pub fn sidebar_item(ui: &mut Ui, icon: Icon, label: &str, active: bool, collapsed: bool) -> bool {
    let w = if collapsed { 60.0 } else { 216.0 };
    let h = if collapsed { 66.0 } else { 40.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let p = ui.painter();
    if active {
        p.rect_filled(rect, CornerRadius::same(10), BG_CHIP);
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(10), BG_CHIP_HOVER);
    }
    let draw_ic = if active {
        match icon {
            Icon::Home => Icon::HomeFilled,
            Icon::Shorts => Icon::ShortsFilled,
            Icon::Subscriptions => Icon::SubscriptionsFilled,
            other => other,
        }
    } else {
        icon
    };
    if collapsed {
        paint_icon(p, pos2(rect.center().x, rect.top() + 24.0), 20.0, draw_ic, if active { Color32::WHITE } else { TEXT_PRIMARY });
        p.text(pos2(rect.center().x, rect.bottom() - 14.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(10.0), if active { Color32::WHITE } else { TEXT_SECONDARY });
    } else {
        paint_icon(p, pos2(rect.left() + 22.0, rect.center().y), 18.5, draw_ic, if active { Color32::WHITE } else { TEXT_PRIMARY });
        p.text(pos2(rect.left() + 52.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(14.0), if active { Color32::WHITE } else { TEXT_PRIMARY });
    }
    resp.clicked()
}

#[cfg(test)]
mod headless_visual_audit {
    use super::*;
    use crate::render::software::SoftwareRasterizer;
    use crate::ui::icons::draw_youtube_logo;
    use crate::ui::theme::{configure_egui, BG_CANVAS, BG_SEARCH, BG_SEARCH_BTN, BG_SIDEBAR, BORDER_SUBTLE};
    use crate::youtube::YouTubeClient;

    fn save_fb_png(path: &str, fb: &[u32], w: usize, h: usize) {
        let mut rgba = Vec::with_capacity(w * h * 4);
        for &px in fb {
            rgba.push(((px >> 16) & 0xFF) as u8);
            rgba.push(((px >> 8) & 0xFF) as u8);
            rgba.push((px & 0xFF) as u8);
            rgba.push(255);
        }
        let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba).unwrap();
        let _ = img.save(path);
    }

    #[tokio::test]
    #[ignore]
    async fn headless_render_all_pages_to_png() {
        let out_dir = r"C:\Users\Doruk\.gemini\antigravity\brain\77ff038c-50e3-4af5-ade3-c695c5043e5a\scratch\headless_audit";
        let _ = std::fs::create_dir_all(out_dir);

        let yt = YouTubeClient::new();
        let home = yt.get_home_feed().await.expect("home feed");
        assert!(home.continuation.is_some(), "Home feed MUST have continuation for infinite scroll!");
        let page2 = yt
            .get_more_home_feed(home.continuation.as_deref().unwrap(), None)
            .await
            .expect("Home infinite scroll page 2 failed");
        assert!(page2.videos.len() >= 10, "Home page 2 returned too few videos: {}", page2.videos.len());
        assert!(page2.continuation.is_some(), "Home page 2 MUST have next continuation!");
        let page3 = yt
            .get_more_home_feed(page2.continuation.as_deref().unwrap(), None)
            .await
            .expect("Home infinite scroll page 3 failed");
        assert!(page3.videos.len() >= 10, "Home page 3 returned too few videos: {}", page3.videos.len());
        println!(
            "INFINITE HOME VERIFIED: p1={} + p2={} + p3={} videos (next={:?})",
            home.videos.len(),
            page2.videos.len(),
            page3.videos.len(),
            page3.continuation
        );

        let shorts = if !home.shorts.is_empty() {
            home.shorts.clone()
        } else {
            yt.get_shorts_feed().await.expect("shorts feed")
        };
        let shorts_p2 = yt.get_more_shorts_feed(1).await.expect("Shorts page 2 failed");
        assert!(shorts_p2.len() >= 5, "Shorts infinite scroll returned too few items");
        println!("INFINITE SHORTS VERIFIED: p1={} + p2={}", shorts.len(), shorts_p2.len());
        let sample_vid = home.videos.first().cloned().expect("sample vid");
        let watch = yt.get_watch_page(&sample_vid.video_id, Some(&sample_vid)).await.ok();
        let short_watch = yt.get_watch_page(&shorts[1].video_id, Some(&shorts[1])).await.ok();
        let search_res = yt.search("daily dose of internet", SearchFilter::All).await.ok();

        let sr = yt.search("HollowBeing", SearchFilter::Channels).await.expect("ch search");
        let hb_id = sr.channels[0].channel_id.clone();
        let ch_home = yt.get_channel(&hb_id).await.expect("ch home");
        let pl_params = ch_home.tabs.iter().find(|t| t.kind == ChannelTabKind::Playlists).and_then(|t| t.params.clone());
        let ch_pl = yt.get_channel_tab(&hb_id, ChannelTabKind::Playlists, pl_params).await.expect("ch pl");
        let posts_params = ch_home.tabs.iter().find(|t| t.kind == ChannelTabKind::Posts).and_then(|t| t.params.clone());
        let ch_posts = yt.get_channel_tab(&hb_id, ChannelTabKind::Posts, posts_params).await.ok();
        let sample_pl = if let Some(first_pl) = ch_pl.playlists.first() {
            yt.get_playlist(&first_pl.playlist_id).await.ok()
        } else {
            None
        };

        let ctx = egui::Context::default();
        configure_egui(&ctx);
        let mut rast = SoftwareRasterizer::new();
        let hw = HardwareProfile::detect();
        let plan = hw.select_decode_plan(DecodeMode::AutoGamingAware, UpscaleMode::Auto, HdrMode::Auto, true, false);
        let mut settings = AppSettings::default();
        let offline = OfflineManager::new(settings.download_dir.clone());
        let mut images = ImageCache::new(yt.http_client().clone(), tokio::runtime::Handle::current(), 64);
        let hk = HotkeyRegistrationReport {
            active_count: 0,
            conflicts: Vec::new(),
        };

        // Warm image cache with real thumbnails & avatars across ALL audited pages!
        for v in home.videos.iter().take(12) {
            let _ = images.get_or_load_wide(None, v.thumbnail_url.as_deref());
            let _ = images.get_or_load_row(None, v.channel_avatar_url.as_deref());
        }
        for s in shorts.iter().take(8) {
            let _ = images.get_or_load_portrait(None, s.thumbnail_url.as_deref());
        }
        if let Some(ref wd) = watch {
            let _ = images.get_or_load_row(None, wd.video.channel_avatar_url.as_deref());
            for rv in wd.related_videos.iter().take(8) {
                let _ = images.get_or_load_wide(None, rv.thumbnail_url.as_deref());
            }
            for c in wd.comments.iter().take(6) {
                let _ = images.get_or_load_row(None, c.author_avatar_url.as_deref());
            }
        }
        if let Some(ref swd) = short_watch {
            let _ = images.get_or_load_row(None, swd.video.channel_avatar_url.as_deref());
            for c in swd.comments.iter().take(8) {
                let _ = images.get_or_load_row(None, c.author_avatar_url.as_deref());
            }
        }
        if let Some(ref sres) = search_res {
            for ch in sres.channels.iter().take(4) {
                let _ = images.get_or_load(None, ch.avatar_url.as_deref());
            }
            for v in sres.videos.iter().take(6) {
                let _ = images.get_or_load_wide(None, v.thumbnail_url.as_deref());
                let _ = images.get_or_load_row(None, v.channel_avatar_url.as_deref());
            }
            for s in sres.shorts.iter().take(6) {
                let _ = images.get_or_load_portrait(None, s.thumbnail_url.as_deref());
            }
        }
        let _ = images.get_or_load_banner(None, ch_home.banner_url.as_deref());
        let _ = images.get_or_load(None, ch_home.avatar_url.as_deref());
        for sh in &ch_home.home_shelves {
            for v in sh.videos.iter().take(6) {
                let _ = images.get_or_load_wide(None, v.thumbnail_url.as_deref());
            }
            for fc in sh.channels.iter().take(6) {
                let _ = images.get_or_load(None, fc.avatar_url.as_deref());
            }
        }
        for pl in ch_pl.playlists.iter().take(12) {
            let _ = images.get_or_load_wide(None, pl.thumbnail_url.as_deref());
        }
        if let Some(ref cp) = ch_posts {
            for p in cp.posts.iter().take(6) {
                let _ = images.get_or_load_row(None, p.author_avatar_url.as_deref());
                if let Some(ref img) = p.image_url {
                    let _ = images.get_or_load_wide(None, Some(img));
                }
            }
        }
        if let Some(ref spl) = sample_pl {
            let _ = images.get_or_load_wide(None, spl.thumbnail_url.as_deref());
            for v in spl.videos.iter().take(8) {
                let _ = images.get_or_load_wide(None, v.thumbnail_url.as_deref());
            }
        }
        for _ in 0..50 {
            images.poll(&ctx);
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        }

        let (w, h) = (1440usize, 900usize);
        let mut fb = vec![0u32; w * h];
        let mut sim_time = 1.0_f64;

        let mut render_page = |name: &str,
                               page: NavPage,
                               cur_vid: Option<&VideoItem>,
                               wd: Option<&WatchPageData>,
                               ch: Option<&ChannelInfo>,
                               pl_data: Option<&PlaylistPageData>,
                               queue_vids: &[VideoItem],
                               osd: Option<(String, f32)>,
                               hover_pt: Option<egui::Pos2>,
                               menu_open: bool,
                               sh_comments: bool,
                               sh_slide_p: f32,
                               scroll_y: f32| {
            let mut raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32, h as f32))),
                ..Default::default()
            };
            if let Some(pt) = hover_pt {
                raw.events.push(egui::Event::PointerMoved(pt));
            }
            if scroll_y != 0.0 {
                raw.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, scroll_y),
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut pm_open = menu_open;
            let mut pm_page = PlayerMenuPage::Quality;
            let mut desc_exp = false;
            let mut sf = SearchFilter::All;
            let mut ch_s_open = false;
            let mut ch_s_q = String::new();
            let mut ch_about = false;
            let mut stab = SettingsTab::HardwareGaming;
            let mut ddraft = String::new();
            let mut sc_open = sh_comments;
            let fake_stats = ActiveVideoStats {
                src_width: 1280,
                src_height: 720,
                out_width: 2560,
                out_height: 1440,
                fps: 60,
                decoded_fps: 60.0,
                dropped_frames: 0,
                badge: "720p60".into(),
                codec: "VP9",
                is_hdr: false,
                is_premium: false,
                is_gpu: true,
                adapter_name: "NVIDIA GeForce RTX 5070 Laptop GPU".into(),
                upscale_label: "NVIDIA RTX VSR".into(),
                vsr_hardware_active: true,
                rtx_hdr_active: false,
                gaming_optimized: false,
                bitrate_kbps: 2800,
            };

            for _ in 0..2 {
                sim_time += 1.0;
                raw.time = Some(sim_time);
                images.begin_frame();
                let mut intents = Vec::new();
                let out = ctx.run(raw.clone(), |ctx| {
                    egui::TopBottomPanel::top("h_top")
                        .exact_height(56.0)
                        .show_separator_line(false)
                        .frame(Frame::new().fill(BG_CANVAS).inner_margin(Margin::symmetric(16, 0)))
                        .show(ctx, |ui| {
                            ui.horizontal_centered(|ui| {
                                let _ = icon_button(ui, Icon::Menu, 18.0, 38.0, TEXT_PRIMARY, Color32::WHITE, "");
                                ui.add_space(6.0);
                                let _ = draw_youtube_logo(ui);
                                let full_w = ctx.screen_rect().width();
                                let cur_x = ui.cursor().min.x;
                                let search_w = (full_w * 0.44).clamp(240.0, 620.0);
                                let left_pad = ((full_w - search_w) * 0.5 - cur_x).max(12.0);
                                ui.add_space(left_pad);
                                ui.scope(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    let input_w = (search_w - 64.0).max(140.0);
                                    Frame::new()
                                        .fill(BG_SEARCH)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .corner_radius(CornerRadius { nw: 20, ne: 0, sw: 20, se: 0 })
                                        .inner_margin(Margin::symmetric(16, 0))
                                        .show(ui, |ui| {
                                            ui.set_min_size(vec2(input_w, 38.0));
                                            ui.set_max_size(vec2(input_w, 38.0));
                                            ui.horizontal_centered(|ui| {
                                                let mut q = if page == NavPage::Search { "daily dose of internet".to_string() } else { String::new() };
                                                let _ = ui.add(egui::TextEdit::singleline(&mut q).hint_text("Search").frame(false));
                                            });
                                        });
                                    let (sbtn_r, _) = ui.allocate_exact_size(vec2(64.0, 40.0), Sense::click());
                                    ui.painter().rect_filled(sbtn_r, CornerRadius { nw: 0, ne: 20, sw: 0, se: 20 }, BG_SEARCH_BTN);
                                    ui.painter().rect_stroke(sbtn_r, CornerRadius { nw: 0, ne: 20, sw: 0, se: 20 }, Stroke::new(1.0_f32, BORDER_SUBTLE), egui::StrokeKind::Inside);
                                    paint_icon(ui.painter(), sbtn_r.center(), 17.0, Icon::Search, TEXT_PRIMARY);
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let (sr, _) = ui.allocate_exact_size(vec2(98.0, 36.0), Sense::click());
                                    ui.painter().rect_stroke(sr, CornerRadius::same(18), Stroke::new(1.0_f32, Color32::from_rgb(64, 64, 64)), egui::StrokeKind::Inside);
                                    paint_icon(ui.painter(), pos2(sr.left() + 20.0, sr.center().y), 17.5, Icon::Account, GREEN_OK);
                                    ui.painter().text(pos2(sr.left() + 36.0, sr.center().y), egui::Align2::LEFT_CENTER, "Sign in", egui::FontId::proportional(13.5), GREEN_OK);
                                    let _ = icon_button(ui, Icon::Settings, 17.0, 36.0, TEXT_PRIMARY, Color32::WHITE, "");
                                });
                            });
                        });
                    if page != NavPage::Watch {
                        egui::SidePanel::left("h_side")
                            .exact_width(240.0)
                            .resizable(false)
                            .show_separator_line(false)
                            .frame(Frame::new().fill(BG_SIDEBAR).inner_margin(Margin::symmetric(12, 8)))
                            .show(ctx, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let _ = sidebar_item(ui, Icon::Home, "Home", page == NavPage::Home, false);
                                let _ = sidebar_item(ui, Icon::Shorts, "Shorts", page == NavPage::Shorts, false);
                                let _ = sidebar_item(ui, Icon::Subscriptions, "Subscriptions", false, false);
                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(12.0);
                                    ui.label(RichText::new("You").size(15.0).strong().color(TEXT_PRIMARY));
                                    let (cr, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    paint_icon(ui.painter(), cr.center(), 12.0, Icon::ChevronRight, TEXT_PRIMARY);
                                });
                                ui.add_space(4.0);
                                let _ = sidebar_item(ui, Icon::History, "History", page == NavPage::History, false);
                                let _ = sidebar_item(ui, Icon::WatchLater, "Watch later", page == NavPage::WatchLater, false);
                                let _ = sidebar_item(ui, Icon::ThumbUp, "Liked videos", page == NavPage::Liked, false);
                                let _ = sidebar_item(ui, Icon::Downloads, "Downloads", page == NavPage::Downloads, false);
                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(12.0);
                                    ui.label(RichText::new("Explore").size(15.0).strong().color(TEXT_PRIMARY));
                                });
                                ui.add_space(4.0);
                                let _ = sidebar_item(ui, Icon::Trending, "Trending", page == NavPage::Trending, false);
                                let _ = sidebar_item(ui, Icon::Gaming, "Gaming", false, false);
                                let _ = sidebar_item(ui, Icon::Music, "Music", false, false);
                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(8.0);
                                let _ = sidebar_item(ui, Icon::Settings, "Settings", false, false);
                            });
                    }
                    egui::CentralPanel::default()
                        .frame(Frame::new().fill(BG_CANVAS).inner_margin(Margin::symmetric(24, 12)))
                        .show(ctx, |ui| {
                            let mut vctx = ViewCtx {
                                settings: &mut settings,
                                hw: &hw,
                                active_plan: &plan,
                                is_gaming: false,
                                offline: &offline,
                                images: &mut images,
                                hotkey_report: &hk,
                                recording_keybind: None,
                                current_video: cur_vid,
                                is_playing: true,
                                pos_secs: 42.0,
                                dur_secs: 300.0,
                                video_loading: false,
                                video_buffered_frac: 0.45,
                                video_texture: None,
                                video_stats: Some(&fake_stats),
                                video_bundle: None,
                                pip_open: false,
                                pip_ghost: false,
                                active_playlist_queue: queue_vids,
                                active_playlist_index: 0,
                                player_osd: osd.as_ref(),
                                player_menu_open: &mut pm_open,
                                player_menu_page: &mut pm_page,
                                watch_desc_expanded: &mut desc_exp,
                                home_loading: false,
                                home_loading_more: false,
                                home_chips: &home.chips,
                                home_videos: &home.videos,
                                home_shorts: &shorts,
                                home_shorts_offset: &mut 0usize,
                                home_has_more: true,
                                selected_home_chip: None,
                                feed_loading: false,
                                feed_videos: &[],
                                shorts_loading: false,
                                shorts_index: 1,
                                shorts_comments_open: &mut sc_open,
                                shorts_slide_progress: sh_slide_p,
                                shorts_slide_dir: 1,
                                shorts_prev_thumb_url: shorts.first().and_then(|s| s.thumbnail_url.as_deref()),
                                shorts_scroll_accum: &mut 0.0_f32,
                                search_query: "daily dose of internet",
                                search_filter: &mut sf,
                                search_loading: false,
                                search_loading_more: false,
                                search_results: search_res.as_ref(),
                                watch_loading: false,
                                watch_data: wd,
                                selected_related_chip: None,
                                comment_sort_newest: false,
                                comment_draft: &mut String::new(),
                                comment_focused: &mut false,
                                reply_target_idx: &mut None,
                                reply_draft: &mut String::new(),
                                watch_live_chat: &[],
                                watch_live_chat_draft: &mut String::new(),
                                channel_loading: false,
                                channel_info: ch,
                                channel_search_open: &mut ch_s_open,
                                channel_search_query: &mut ch_s_q,
                                channel_about_open: &mut ch_about,
                                playlist_loading: false,
                                playlist_data: pl_data,
                                settings_tab: &mut stab,
                                download_dir_draft: &mut ddraft,
                                auth_busy: false,
                                auth_status: None,
                            };
                            match page {
                                NavPage::Home => render_home(ui, &mut vctx, &mut intents),
                                NavPage::Shorts => render_shorts(ui, &mut vctx, &mut intents),
                                NavPage::Watch => render_watch(ui, &mut vctx, &mut intents),
                                NavPage::Search => render_search(ui, &mut vctx, &mut intents),
                                NavPage::Channel => render_channel(ui, &mut vctx, &mut intents),
                                NavPage::Playlist => render_playlist_page(ui, &mut vctx, &mut intents),
                                NavPage::Settings => render_settings(ui, &mut vctx, &mut intents),
                                NavPage::History => render_history_page(ui, &home.videos[..home.videos.len().min(12)], false, false, vctx.images, &mut intents),
                                NavPage::WatchLater => render_playlist_collection_page(ui, "Watch later", "Doruk", &home.videos[..home.videos.len().min(12)], false, "Empty", true, vctx.images, &mut intents),
                                NavPage::Subscriptions => render_subscriptions_page(ui, &home.videos[..home.videos.len().min(12)], false, vctx.images, &mut intents),
                                NavPage::Trending => render_explore_page(ui, "Trending", Icon::Trending, &home.videos[..home.videos.len().min(12)], false, "Empty", vctx.images, &mut intents),
                                _ => {}
                            }
                        });
                    if page == NavPage::Home {
                        if let Some(cv) = cur_vid {
                            render_miniplayer(ctx, cv, true, 42.0, 300.0, None, &mut images, &mut intents);
                        }
                    }
                });
                images.end_frame();
                rast.apply_textures_delta(&out.textures_delta);
                let clipped = ctx.tessellate(out.shapes, 1.0);
                rast.paint(&mut fb, w, h, 1.0, BG_CANVAS, &clipped);
                rast.free_textures(&out.textures_delta);
            }
            save_fb_png(&format!("{out_dir}\\{name}.png"), &fb, w, h);
        };

        render_page("01_home", NavPage::Home, None, None, None, None, &[], None, None, false, false, 1.0, 0.0);
        render_page("02_home_miniplayer", NavPage::Home, Some(&sample_vid), None, None, None, &[], None, Some(pos2(1240.0, 740.0)), false, false, 1.0, 0.0);
        render_page("03_shorts_hover", NavPage::Shorts, Some(&shorts[1]), short_watch.as_ref(), None, None, &[], None, Some(pos2(720.0, 420.0)), false, false, 1.0, 0.0);
        render_page("04_shorts_comments", NavPage::Shorts, Some(&shorts[1]), short_watch.as_ref(), None, None, &[], None, None, false, true, 1.0, 0.0);
        render_page("05_watch_vsr_menu", NavPage::Watch, Some(&sample_vid), watch.as_ref(), None, None, &[], None, Some(pos2(500.0, 350.0)), true, false, 1.0, 0.0);
        render_page("06_channel_home", NavPage::Channel, None, None, Some(&ch_home), None, &[], None, None, false, false, 1.0, 0.0);
        render_page("07_channel_playlists", NavPage::Channel, None, None, Some(&ch_pl), None, &[], None, None, false, false, 1.0, 0.0);
        render_page("08_search", NavPage::Search, None, None, None, None, &[], None, None, false, false, 1.0, 0.0);
        if let Some(ref cp) = ch_posts {
            render_page("09_channel_posts", NavPage::Channel, None, None, Some(cp), None, &[], None, None, false, false, 1.0, 0.0);
        }
        if let Some(ref spl) = sample_pl {
            render_page("10_playlist", NavPage::Playlist, None, None, None, Some(spl), &[], None, None, false, false, 1.0, 0.0);
        }
        render_page("11_settings", NavPage::Settings, None, None, None, None, &[], None, None, false, false, 1.0, 0.0);
        render_page("12_watch_queue_osd", NavPage::Watch, Some(&sample_vid), watch.as_ref(), None, None, &home.videos[..home.videos.len().min(6)], Some(("+10s".to_string(), 1.0)), Some(pos2(500.0, 350.0)), false, false, 1.0, 0.0);
        render_page("13_history", NavPage::History, None, None, None, None, &[], None, None, false, false, 1.0, 0.0);
        render_page("14_watch_later", NavPage::WatchLater, None, None, None, None, &[], None, None, false, false, 1.0, 0.0);
        render_page("15_subscriptions", NavPage::Subscriptions, None, None, None, None, &[], None, None, false, false, 1.0, 0.0);
        render_page("16_trending", NavPage::Trending, None, None, None, None, &[], None, None, false, false, 1.0, 0.0);
    }
}
