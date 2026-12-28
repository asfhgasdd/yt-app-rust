use crate::model::{
    AccountInfo, ChannelInfo, ChannelPlaylistCard, ChannelPost, ChannelShelf, ChannelTabInfo,
    ChannelTabKind, FeaturedChannel, FeedChip, HomeFeed, LiveChatMessage, PlaylistPageData,
    SearchResults, SubscriptionChannel, VideoChapter, VideoComment, VideoItem, WatchPageData,
    parse_duration_text,
};
use serde_json::Value;

pub fn text_of(val: &Value) -> Option<String> {
    if let Some(s) = val.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(s) = val.get("simpleText").and_then(|v| v.as_str()) {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(runs) = val.get("runs").and_then(|v| v.as_array()) {
        let combined: String = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect();
        let t = combined.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(c) = val.get("content").and_then(|v| v.as_str()) {
        let t = c.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    None
}

pub fn best_thumbnail(val: &Value) -> Option<String> {
    let arr = val
        .get("thumbnails")
        .and_then(|v| v.as_array())
        .or_else(|| val.pointer("/thumbnail/thumbnails").and_then(|v| v.as_array()))
        .or_else(|| val.pointer("/image/sources").and_then(|v| v.as_array()))
        .or_else(|| val.pointer("/sources").and_then(|v| v.as_array()))?;

    let mut best_url: Option<String> = None;
    let mut best_w: u64 = 0;
    for t in arr {
        let Some(url) = t.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        let w = t.get("width").and_then(|v| v.as_u64()).unwrap_or(0);
        if best_url.is_none() || (w >= best_w && w <= 1280) {
            best_w = w;
            best_url = Some(normalize_url(url));
        }
    }
    best_url
}

fn normalize_url(u: &str) -> String {
    if u.starts_with("//") {
        format!("https:{u}")
    } else {
        u.to_string()
    }
}

/// Parse a `videoRenderer`, `compactVideoRenderer`, `gridVideoRenderer`, `playlistVideoRenderer`,
/// or new `lockupViewModel` into a `VideoItem`.
pub fn parse_video_renderer(v: &Value) -> Option<VideoItem> {
    // 1. Modern YouTube `lockupViewModel` (used heavily on 2025/2026 desktop Home!)
    if let Some(content_id) = v.get("contentId").and_then(|x| x.as_str()) {
        if content_id.len() == 11 {
            return parse_lockup_view_model(v, content_id);
        }
    }

    let video_id = v.get("videoId").and_then(|x| x.as_str())?;
    if video_id.len() < 8 {
        return None;
    }

    let title = v
        .get("title")
        .and_then(text_of)
        .unwrap_or_else(|| "Untitled video".to_string());

    let channel_run = v
        .pointer("/ownerText/runs/0")
        .or_else(|| v.pointer("/longBylineText/runs/0"))
        .or_else(|| v.pointer("/shortBylineText/runs/0"));

    let channel_name = channel_run
        .and_then(|r| r.get("text").and_then(|t| t.as_str()))
        .map(|s| s.to_string())
        .or_else(|| v.get("ownerText").and_then(text_of))
        .or_else(|| v.get("shortBylineText").and_then(text_of))
        .unwrap_or_else(|| "YouTube".to_string());

    let channel_id = channel_run
        .and_then(|r| r.pointer("/navigationEndpoint/browseEndpoint/browseId"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());

    let channel_avatar_url = v
        .pointer("/channelThumbnailSupportedRenderers/channelThumbnailWithLinkRenderer/thumbnail")
        .and_then(best_thumbnail)
        .or_else(|| v.pointer("/channelThumbnail").and_then(best_thumbnail));

    let mut duration_text = v.get("lengthText").and_then(text_of);
    let mut is_short = v.pointer("/navigationEndpoint/reelWatchEndpoint").is_some();
    if let Some(overlays) = v.get("thumbnailOverlays").and_then(|o| o.as_array()) {
        for ov in overlays {
            if let Some(ts) = ov.get("thumbnailOverlayTimeStatusRenderer") {
                if ts.get("style").and_then(|s| s.as_str()) == Some("SHORTS") {
                    is_short = true;
                }
                if duration_text.is_none() {
                    if let Some(t) = ts.get("text").and_then(text_of) {
                        if t.eq_ignore_ascii_case("SHORTS") {
                            is_short = true;
                        } else {
                            duration_text = Some(t);
                        }
                    }
                }
            }
        }
    }
    if let Some(url) = v
        .pointer("/navigationEndpoint/commandMetadata/webCommandMetadata/url")
        .and_then(|u| u.as_str())
    {
        if url.contains("/shorts/") {
            is_short = true;
        }
    }
    let duration_secs = duration_text.as_deref().and_then(parse_duration_text);
    let title_lower = title.to_ascii_lowercase();
    if title_lower.contains("#shorts") || title_lower.contains("#short ") {
        is_short = true;
    }

    let view_count_text = v
        .get("shortViewCountText")
        .and_then(text_of)
        .or_else(|| v.get("viewCountText").and_then(text_of));

    let published_text = v.get("publishedTimeText").and_then(text_of);

    let mut badges = Vec::new();
    let mut is_live = false;
    if let Some(arr) = v.get("badges").and_then(|b| b.as_array()) {
        for b in arr {
            if let Some(lbl) = b
                .pointer("/metadataBadgeRenderer/label")
                .and_then(|x| x.as_str())
            {
                if lbl.eq_ignore_ascii_case("LIVE") {
                    is_live = true;
                }
                badges.push(lbl.to_string());
            }
        }
    }
    if duration_text.is_none()
        && view_count_text
            .as_deref()
            .map(|s| s.to_ascii_lowercase().contains("watching"))
            .unwrap_or(false)
    {
        is_live = true;
    }

    let description_snippet = v
        .pointer("/detailedMetadataSnippets/0/snippetText")
        .and_then(text_of)
        .or_else(|| v.get("descriptionSnippet").and_then(text_of));

    let thumbnail_url = v
        .get("thumbnail")
        .and_then(best_thumbnail)
        .or_else(|| Some(format!("https://i.ytimg.com/vi/{video_id}/hq720.jpg")));

    Some(VideoItem {
        video_id: video_id.to_string(),
        title,
        channel_name,
        channel_id,
        channel_avatar_url,
        view_count_text,
        published_text,
        duration_secs,
        duration_text,
        thumbnail_url,
        description_snippet,
        is_live,
        is_short,
        badges,
        is_liked: None,
        is_disliked: None,
        local_audio_path: None,
        local_video_path: None,
        local_thumb_path: None,
        file_size_bytes: None,
    })
}

fn parse_lockup_view_model(v: &Value, video_id: &str) -> Option<VideoItem> {
    let content_type = v.get("contentType").and_then(|x| x.as_str()).unwrap_or("");
    if content_type.contains("PLAYLIST") || content_type.contains("PODCAST") {
        return None;
    }
    let is_short = content_type.contains("SHORT")
        || v.pointer("/rendererContext/commandContext/onTap/innertubeCommand/reelWatchEndpoint")
            .is_some();

    let title = v
        .pointer("/metadata/lockupMetadataViewModel/title/content")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())?;

    let mut channel_name = String::new();
    let mut view_count_text = None;
    let mut published_text = None;

    if let Some(rows) = v
        .pointer("/metadata/lockupMetadataViewModel/metadata/contentMetadataViewModel/metadataRows")
        .and_then(|r| r.as_array())
    {
        for (ri, row) in rows.iter().enumerate() {
            if let Some(parts) = row.get("metadataParts").and_then(|p| p.as_array()) {
                for part in parts {
                    if let Some(txt) = part.pointer("/text/content").and_then(|t| t.as_str()) {
                        let t = txt.trim();
                        if t.is_empty() {
                            continue;
                        }
                        let lower = t.to_ascii_lowercase();
                        let looks_like_views =
                            lower.contains("view") || lower.contains("watching");
                        let looks_like_time = lower.contains("ago")
                            || lower.starts_with("streamed")
                            || lower.starts_with("premiered")
                            || lower.contains("scheduled");
                        if looks_like_views && view_count_text.is_none() {
                            view_count_text = Some(t.to_string());
                        } else if looks_like_time && published_text.is_none() {
                            published_text = Some(t.to_string());
                        } else if ri == 0 && channel_name.is_empty() && !looks_like_views && !looks_like_time {
                            channel_name = t.to_string();
                        } else if view_count_text.is_none() {
                            view_count_text = Some(t.to_string());
                        } else if published_text.is_none() {
                            published_text = Some(t.to_string());
                        }
                    }
                }
            }
        }
    }
    if channel_name.is_empty() {
        channel_name = "YouTube".to_string();
    }

    let channel_avatar_url = v
        .pointer("/metadata/lockupMetadataViewModel/image/decoratedAvatarViewModel/avatar/avatarViewModel/image")
        .and_then(best_thumbnail);

    let channel_id = v
        .pointer("/metadata/lockupMetadataViewModel/image/decoratedAvatarViewModel/rendererContext/commandContext/onTap/innertubeCommand/browseEndpoint/browseId")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());

    let thumbnail_url = v
        .pointer("/contentImage/thumbnailViewModel/image")
        .and_then(best_thumbnail)
        .or_else(|| Some(format!("https://i.ytimg.com/vi/{video_id}/hq720.jpg")));

    let mut duration_text = None;
    let mut is_live = false;
    if let Some(overlays) = v
        .pointer("/contentImage/thumbnailViewModel/overlays")
        .and_then(|o| o.as_array())
    {
        for ov in overlays {
            if let Some(badges) = ov
                .pointer("/thumbnailBottomOverlayViewModel/badges")
                .and_then(|b| b.as_array())
            {
                for b in badges {
                    if let Some(t) = b
                        .pointer("/thumbnailBadgeViewModel/text")
                        .and_then(|x| x.as_str())
                    {
                        if t.eq_ignore_ascii_case("LIVE") {
                            is_live = true;
                        } else if duration_text.is_none() {
                            duration_text = Some(t.to_string());
                        }
                    }
                }
            }
            if let Some(badges) = ov
                .pointer("/thumbnailOverlayBadgeViewModel/thumbnailBadges")
                .and_then(|b| b.as_array())
            {
                for b in badges {
                    if let Some(t) = b
                        .pointer("/thumbnailBadgeViewModel/text")
                        .and_then(|x| x.as_str())
                    {
                        if t.eq_ignore_ascii_case("LIVE") {
                            is_live = true;
                        } else if duration_text.is_none() {
                            duration_text = Some(t.to_string());
                        }
                    }
                }
            }
        }
    }

    let duration_secs = duration_text.as_deref().and_then(parse_duration_text);

    Some(VideoItem {
        video_id: video_id.to_string(),
        title,
        channel_name,
        channel_id,
        channel_avatar_url,
        view_count_text,
        published_text,
        duration_secs,
        duration_text,
        thumbnail_url,
        description_snippet: None,
        is_live,
        is_short,
        badges: Vec::new(),
        is_liked: None,
        is_disliked: None,
        local_audio_path: None,
        local_video_path: None,
        local_thumb_path: None,
        file_size_bytes: None,
    })
}

fn parse_shorts_lockup(v: &Value) -> Option<VideoItem> {
    let vid = v
        .pointer("/onTap/innertubeCommand/reelWatchEndpoint/videoId")
        .or_else(|| v.pointer("/navigationEndpoint/reelWatchEndpoint/videoId"))
        .or_else(|| v.get("videoId"))
        .and_then(|x| x.as_str())?;
    let title = v
        .pointer("/overlayMetadata/primaryText/content")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .or_else(|| v.get("headline").and_then(text_of))
        .unwrap_or_else(|| "YouTube Short".to_string());
    let views = v
        .pointer("/overlayMetadata/secondaryText/content")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .or_else(|| v.get("viewCountText").and_then(text_of));
    let thumb = v
        .pointer("/thumbnailViewModel/thumbnailViewModel/image")
        .and_then(best_thumbnail)
        .or_else(|| v.get("thumbnail").and_then(best_thumbnail))
        .or_else(|| Some(format!("https://i.ytimg.com/vi/{vid}/oardefault.jpg")));

    Some(VideoItem {
        video_id: vid.to_string(),
        title,
        channel_name: "Shorts".to_string(),
        channel_id: None,
        channel_avatar_url: None,
        view_count_text: views,
        published_text: None,
        duration_secs: Some(60),
        duration_text: Some("SHORTS".to_string()),
        thumbnail_url: thumb,
        description_snippet: None,
        is_live: false,
        is_short: true,
        badges: vec!["SHORTS".to_string()],
        is_liked: None,
        is_disliked: None,
        local_audio_path: None,
        local_video_path: None,
        local_thumb_path: None,
        file_size_bytes: None,
    })
}

fn collect_videos_and_shorts_recursive(
    node: &Value,
    videos: &mut Vec<VideoItem>,
    shorts: &mut Vec<VideoItem>,
    continuation: &mut Option<String>,
) {
    match node {
        Value::Object(map) => {
            // Never collect sponsored/ad cards into organic feeds, search, or Up Next!
            if map.contains_key("adSlotRenderer")
                || map.contains_key("promotedSparklesWebRenderer")
                || map.contains_key("promotedVideoRenderer")
                || map.contains_key("displayAdRenderer")
            {
                return;
            }
            for key in [
                "videoRenderer",
                "compactVideoRenderer",
                "gridVideoRenderer",
                "playlistVideoRenderer",
                "lockupViewModel",
            ] {
                if let Some(vr) = map.get(key) {
                    if let Some(item) = parse_video_renderer(vr) {
                        if !videos.iter().any(|e| e.video_id == item.video_id) {
                            videos.push(item);
                        }
                        return;
                    }
                }
            }
            for key in ["shortsLockupViewModel", "reelItemRenderer"] {
                if let Some(sr) = map.get(key) {
                    if let Some(item) = parse_shorts_lockup(sr) {
                        if !shorts.iter().any(|e| e.video_id == item.video_id) {
                            shorts.push(item);
                        }
                        return;
                    }
                }
            }
            if continuation.is_none() {
                if let Some(tok) = map
                    .get("continuationItemRenderer")
                    .and_then(|c| {
                        c.pointer("/continuationEndpoint/continuationCommand/token")
                            .and_then(|t| t.as_str())
                    })
                {
                    *continuation = Some(tok.to_string());
                }
            }
            for v in map.values() {
                collect_videos_and_shorts_recursive(v, videos, shorts, continuation);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_videos_and_shorts_recursive(item, videos, shorts, continuation);
            }
        }
        _ => {}
    }
}

fn collect_chips_recursive(node: &Value, chips: &mut Vec<FeedChip>) {
    match node {
        Value::Object(map) => {
            if let Some(chip) = map.get("chipCloudChipRenderer") {
                if let Some(label) = chip.get("text").and_then(text_of) {
                    let is_selected = chip
                        .get("isSelected")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let token = chip
                        .pointer("/navigationEndpoint/continuationCommand/token")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if !chips.iter().any(|c| c.label == label) {
                        chips.push(FeedChip {
                            label,
                            token,
                            is_selected,
                        });
                    }
                }
                return;
            }
            if let Some(vm) = map.get("chipViewModel") {
                if let Some(label) = vm.get("text").and_then(|v| v.as_str()) {
                    let is_selected = vm.get("selected").and_then(|v| v.as_bool()).unwrap_or(false);
                    let token = vm
                        .pointer("/onTap/innertubeCommand/continuationCommand/token")
                        .or_else(|| vm.pointer("/tapCommand/innertubeCommand/continuationCommand/token"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if !label.is_empty() && !chips.iter().any(|c| c.label == label) {
                        chips.push(FeedChip {
                            label: label.to_string(),
                            token,
                            is_selected,
                        });
                    }
                }
                return;
            }
            for v in map.values() {
                collect_chips_recursive(v, chips);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_chips_recursive(item, chips);
            }
        }
        _ => {}
    }
}

/// Walk YouTube's `FEwhat_to_watch` Home response preserving exact personalized `richItemRenderer`
/// order while keeping `Shorts` in `shorts` and NEVER flattening `Breaking news` / `Top news` /
/// `Playables` / `adSlotRenderer` shelves into the top of the personalized video grid!
fn collect_home_grid_recursive(
    node: &Value,
    videos: &mut Vec<VideoItem>,
    shorts: &mut Vec<VideoItem>,
    continuation: &mut Option<String>,
) {
    match node {
        Value::Object(map) => {
            if map.contains_key("adSlotRenderer")
                || map.contains_key("promotedSparklesWebRenderer")
                || map.contains_key("promotedVideoRenderer")
                || map.contains_key("displayAdRenderer")
                || map.contains_key("statementBannerRenderer")
            {
                return;
            }
            // Separate richSectionRenderer shelves (Shorts, Breaking news, Top news, Playables, etc.)
            // so Breaking News videos NEVER hijack rows 1-2 of the user's personalized Home grid!
            if let Some(sec) = map.get("richSectionRenderer") {
                // Still extract all Shorts from Shorts shelves inside richSectionRenderer!
                let mut ignored_shelf_vids = Vec::new();
                let mut ignored_cont = None;
                collect_videos_and_shorts_recursive(sec, &mut ignored_shelf_vids, shorts, &mut ignored_cont);
                return;
            }
            if let Some(ri) = map.get("richItemRenderer") {
                collect_videos_and_shorts_recursive(ri, videos, shorts, continuation);
                return;
            }
            for key in [
                "videoRenderer",
                "compactVideoRenderer",
                "gridVideoRenderer",
                "playlistVideoRenderer",
                "lockupViewModel",
            ] {
                if let Some(vr) = map.get(key) {
                    if let Some(item) = parse_video_renderer(vr) {
                        if !videos.iter().any(|e| e.video_id == item.video_id) {
                            videos.push(item);
                        }
                        return;
                    }
                }
            }
            for key in ["shortsLockupViewModel", "reelItemRenderer"] {
                if let Some(sr) = map.get(key) {
                    if let Some(item) = parse_shorts_lockup(sr) {
                        if !shorts.iter().any(|e| e.video_id == item.video_id) {
                            shorts.push(item);
                        }
                        return;
                    }
                }
            }
            if continuation.is_none() {
                if let Some(tok) = map
                    .get("continuationItemRenderer")
                    .and_then(|c| {
                        c.pointer("/continuationEndpoint/continuationCommand/token")
                            .and_then(|t| t.as_str())
                    })
                {
                    *continuation = Some(tok.to_string());
                }
            }
            for v in map.values() {
                collect_home_grid_recursive(v, videos, shorts, continuation);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_home_grid_recursive(item, videos, shorts, continuation);
            }
        }
        _ => {}
    }
}

pub fn parse_home_feed(root: &Value) -> HomeFeed {
    let mut chips = Vec::new();
    let mut videos = Vec::new();
    let mut shorts = Vec::new();
    let mut continuation = None;

    collect_chips_recursive(root, &mut chips);
    collect_home_grid_recursive(root, &mut videos, &mut shorts, &mut continuation);

    HomeFeed {
        chips,
        videos,
        shorts,
        continuation,
    }
}

pub fn parse_search_results(query: &str, root: &Value) -> SearchResults {
    let mut videos = Vec::new();
    let mut shorts = Vec::new();
    let mut channels = Vec::new();
    let mut continuation = None;

    collect_videos_and_shorts_recursive(root, &mut videos, &mut shorts, &mut continuation);
    collect_channels_recursive(root, &mut channels);

    // Move any Shorts-flagged videoRenderer items into `shorts` so Search renders an authentic 2:3 Shorts shelf!
    let mut regular_videos = Vec::with_capacity(videos.len());
    for v in videos {
        if v.is_short {
            if !shorts.iter().any(|s| s.video_id == v.video_id) {
                shorts.push(v);
            }
        } else {
            regular_videos.push(v);
        }
    }

    SearchResults {
        query: query.to_string(),
        videos: regular_videos,
        shorts,
        channels,
        continuation,
    }
}

fn collect_channels_recursive(node: &Value, channels: &mut Vec<SubscriptionChannel>) {
    match node {
        Value::Object(map) => {
            if let Some(cr) = map.get("channelRenderer") {
                if let Some(cid) = cr.get("channelId").and_then(|v| v.as_str()) {
                    let name = cr
                        .get("title")
                        .and_then(text_of)
                        .unwrap_or_else(|| "Channel".to_string());
                    let avatar = cr.get("thumbnail").and_then(best_thumbnail);
                    let subscriber_count = cr
                        .get("videoCountText")
                        .and_then(text_of)
                        .or_else(|| cr.get("subscriberCountText").and_then(text_of));
                    let description = cr.get("descriptionSnippet").and_then(text_of);
                    if !channels.iter().any(|c| c.channel_id == cid) {
                        channels.push(SubscriptionChannel {
                            channel_id: cid.to_string(),
                            name,
                            avatar_url: avatar,
                            has_new_content: false,
                            subscriber_count,
                            description,
                        });
                    }
                }
                return;
            }
            for v in map.values() {
                collect_channels_recursive(v, channels);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_channels_recursive(item, channels);
            }
        }
        _ => {}
    }
}

pub fn parse_watch_page(video_id: &str, fallback: Option<&VideoItem>, root: &Value) -> WatchPageData {
    let mut title = fallback
        .map(|f| f.title.clone())
        .unwrap_or_else(|| "YouTube Video".to_string());
    let mut channel_name = fallback
        .map(|f| f.channel_name.clone())
        .unwrap_or_else(|| "YouTube".to_string());
    let mut channel_id = fallback.and_then(|f| f.channel_id.clone());
    let mut channel_avatar_url = fallback.and_then(|f| f.channel_avatar_url.clone());
    let mut view_count_text = fallback.and_then(|f| f.view_count_text.clone());
    let mut date_text = fallback.and_then(|f| f.published_text.clone());
    let mut subscriber_count = None;
    let mut is_subscribed = false;
    let mut like_count_text = None;
    let mut is_liked = None;
    let mut full_description = String::new();
    let mut comment_count_text = None;
    let mut comments_continuation = None;

    let primary_contents = root
        .pointer("/contents/twoColumnWatchNextResults/results/results/contents")
        .and_then(|v| v.as_array());

    if let Some(items) = primary_contents {
        for item in items {
            if let Some(p) = item.get("videoPrimaryInfoRenderer") {
                if let Some(t) = p.get("title").and_then(text_of) {
                    title = t;
                }
                if let Some(vc) = p
                    .pointer("/viewCount/videoViewCountRenderer/viewCount")
                    .and_then(text_of)
                    .or_else(|| {
                        p.pointer("/viewCount/videoViewCountRenderer/shortViewCount")
                            .and_then(text_of)
                    })
                {
                    view_count_text = Some(vc);
                }
                if let Some(dt) = p.get("dateText").and_then(text_of) {
                    date_text = Some(dt);
                }
                // Extract Like count from segmentedLikeDislikeButtonViewModel or toggleButtonRenderer
                if let Some(lt) = find_like_count_text(p) {
                    like_count_text = Some(lt);
                }
                if let Some(liked) = find_is_liked(p) {
                    is_liked = Some(liked);
                }
            }
            if let Some(s) = item.get("videoSecondaryInfoRenderer") {
                if let Some(owner) = s.pointer("/owner/videoOwnerRenderer") {
                    if let Some(cn) = owner.get("title").and_then(text_of) {
                        channel_name = cn;
                    }
                    if let Some(cid) = owner
                        .pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId")
                        .and_then(|v| v.as_str())
                    {
                        channel_id = Some(cid.to_string());
                    }
                    if let Some(av) = owner.get("thumbnail").and_then(best_thumbnail) {
                        channel_avatar_url = Some(av);
                    }
                    if let Some(sub) = owner.get("subscriberCountText").and_then(text_of) {
                        subscriber_count = Some(sub);
                    }
                }
                if let Some(sub_btn) = s.pointer("/subscribeButton/subscribeButtonRenderer") {
                    is_subscribed = sub_btn
                        .get("subscribed")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                }
                if let Some(desc) = s
                    .pointer("/attributedDescription/content")
                    .and_then(|v| v.as_str())
                    .map(|st| st.to_string())
                    .or_else(|| s.get("description").and_then(text_of))
                {
                    full_description = desc;
                }
            }
            if let Some(sec) = item.get("itemSectionRenderer") {
                let is_comment_sec = sec.get("sectionIdentifier").and_then(|v| v.as_str())
                    == Some("comment-item-section")
                    || sec.get("targetId").and_then(|v| v.as_str()) == Some("comments-section");
                if let Some(arr) = sec.get("contents").and_then(|v| v.as_array()) {
                    for c in arr {
                        if let Some(tok) = c
                            .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
                            .and_then(|v| v.as_str())
                        {
                            if is_comment_sec || comments_continuation.is_none() {
                                comments_continuation = Some(tok.to_string());
                            }
                        }
                        if comment_count_text.is_none() {
                            if let Some(ct) = c
                                .pointer("/commentsEntryPointHeaderRenderer/commentCount")
                                .and_then(text_of)
                            {
                                comment_count_text = Some(ct);
                            }
                        }
                    }
                }
            }
        }
    }

    // Fallback: extract comments continuation token from engagementPanels (modern YouTube layout!)
    if comments_continuation.is_none() {
        comments_continuation = find_comments_continuation_in_panels(root);
    }

    // Parse official structured YouTube chapters (manual + auto-generated) from Innertube `/next`,
    // falling back to description timestamps (`0:00 Intro`, `1:24 Gameplay`, ...).
    let mut chapters = parse_chapters_from_next_json(root);
    if chapters.is_empty() {
        chapters = parse_chapters_from_description(&full_description);
    }

    // Secondary column: Recommended / Up Next videos + filter chips
    let mut related_videos = Vec::new();
    let mut related_shorts = Vec::new();
    let mut related_chips = Vec::new();
    let mut _rel_cont = None;
    if let Some(sec) = root.pointer("/contents/twoColumnWatchNextResults/secondaryResults") {
        collect_chips_recursive(sec, &mut related_chips);
        collect_videos_and_shorts_recursive(sec, &mut related_videos, &mut related_shorts, &mut _rel_cont);
    }
    // Always provide authentic YouTube Up Next filter chips (`All`, `From <Channel>`, `Related`)
    if related_chips.is_empty() && !related_videos.is_empty() {
        related_chips.push(FeedChip {
            label: "All".to_string(),
            token: None,
            is_selected: true,
        });
        if !channel_name.is_empty() && channel_name != "YouTube" {
            related_chips.push(FeedChip {
                label: format!("From {channel_name}"),
                token: None,
                is_selected: false,
            });
        }
        related_chips.push(FeedChip {
            label: "Related".to_string(),
            token: None,
            is_selected: false,
        });
    }

    let video = VideoItem {
        video_id: video_id.to_string(),
        title,
        channel_name,
        channel_id,
        channel_avatar_url,
        view_count_text,
        published_text: date_text.clone(),
        duration_secs: fallback.and_then(|f| f.duration_secs),
        duration_text: fallback.and_then(|f| f.duration_text.clone()),
        thumbnail_url: fallback
            .and_then(|f| f.thumbnail_url.clone())
            .or_else(|| Some(format!("https://i.ytimg.com/vi/{video_id}/maxresdefault.jpg"))),
        description_snippet: None,
        is_live: fallback.map(|f| f.is_live).unwrap_or(false),
        is_short: fallback.map(|f| f.is_short).unwrap_or(false),
        badges: fallback.map(|f| f.badges.clone()).unwrap_or_default(),
        is_liked,
        is_disliked: None,
        local_audio_path: fallback.and_then(|f| f.local_audio_path.clone()),
        local_video_path: fallback.and_then(|f| f.local_video_path.clone()),
        local_thumb_path: fallback.and_then(|f| f.local_thumb_path.clone()),
        file_size_bytes: fallback.and_then(|f| f.file_size_bytes),
    };

    let live_chat_continuation = find_live_chat_continuation(root);
    let create_comment_params = find_string_field(root, "createCommentParams");
    let mut video = video;
    if live_chat_continuation.is_some() {
        video.is_live = true;
    }

    WatchPageData {
        video,
        subscriber_count,
        is_subscribed,
        like_count_text,
        date_text,
        full_description,
        chapters,
        related_videos,
        related_chips,
        comment_count_text,
        comments_continuation,
        create_comment_params,
        live_chat_continuation,
        live_chat_send_params: None,
        comments: Vec::new(),
    }
}

fn find_live_chat_continuation(root: &Value) -> Option<String> {
    let conts = root
        .pointer("/contents/twoColumnWatchNextResults/conversationBar/liveChatRenderer/continuations")
        .and_then(|v| v.as_array())?;
    for c in conts {
        for key in [
            "reloadContinuationData",
            "invalidationContinuationData",
            "timedContinuationData",
        ] {
            if let Some(tok) = c.get(key).and_then(|d| d.get("continuation")).and_then(|v| v.as_str()) {
                if !tok.is_empty() {
                    return Some(tok.to_string());
                }
            }
        }
    }
    None
}

pub fn find_string_field(node: &Value, field: &str) -> Option<String> {
    match node {
        Value::Object(map) => {
            if let Some(s) = map.get(field).and_then(|v| v.as_str()) {
                if !s.is_empty() {
                    return Some(s.to_string());
                }
            }
            for v in map.values() {
                if let Some(found) = find_string_field(v, field) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_string_field(item, field) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn find_like_count_text(node: &Value) -> Option<String> {
    match node {
        Value::Object(map) => {
            if let Some(like_vm) = map.get("likeButtonViewModel") {
                if let Some(t) = like_vm
                    .pointer("/likeButtonViewModel/toggleButtonViewModel/toggleButtonViewModel/defaultButtonViewModel/buttonViewModel/title")
                    .and_then(|v| v.as_str())
                {
                    if !t.is_empty() && t != "Like" {
                        return Some(t.to_string());
                    }
                }
            }
            for v in map.values() {
                if let Some(found) = find_like_count_text(v) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_like_count_text(item) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn find_is_liked(node: &Value) -> Option<bool> {
    match node {
        Value::Object(map) => {
            if let Some(status) = map.get("likeStatus").and_then(|v| v.as_str()) {
                return Some(status.eq_ignore_ascii_case("LIKE"));
            }
            for v in map.values() {
                if let Some(found) = find_is_liked(v) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_is_liked(item) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

pub fn parse_chapters_from_next_json(root: &Value) -> Vec<VideoChapter> {
    let mut chapters = Vec::new();

    // 1. Official player bar chapter markers (`multiMarkersPlayerBarRenderer.markersMap[*].value.chapters`)
    if let Some(markers_map) = root
        .pointer("/playerOverlays/playerOverlayRenderer/decoratedPlayerBarRenderer/decoratedPlayerBarRenderer/playerBar/multiMarkersPlayerBarRenderer/markersMap")
        .and_then(|v| v.as_array())
    {
        for entry in markers_map {
            if let Some(arr) = entry.pointer("/value/chapters").and_then(|v| v.as_array()) {
                for ch in arr {
                    let Some(r) = ch.get("chapterRenderer") else {
                        continue;
                    };
                    let title = r.get("title").and_then(text_of).unwrap_or_default();
                    let start_ms = r.get("timeRangeStartMillis").and_then(|v| {
                        v.as_u64()
                            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                    });
                    if let Some(ms) = start_ms {
                        if !title.trim().is_empty() {
                            let secs = ms / 1000;
                            chapters.push(VideoChapter {
                                title: title.trim().to_string(),
                                start_secs: ms as f64 / 1000.0,
                                time_text: crate::model::format_duration(secs),
                            });
                        }
                    }
                }
                if !chapters.is_empty() {
                    break;
                }
            }
        }
    }

    // 2. Engagement panel chapter list (`macroMarkersListRenderer.contents[*].macroMarkersListItemRenderer`)
    if chapters.is_empty() {
        if let Some(panels) = root.get("engagementPanels").and_then(|v| v.as_array()) {
            for panel in panels {
                let items = panel
                    .pointer("/engagementPanelSectionListRenderer/content/macroMarkersListRenderer/contents")
                    .and_then(|v| v.as_array());
                if let Some(arr) = items {
                    for item in arr {
                        let Some(r) = item.get("macroMarkersListItemRenderer") else {
                            continue;
                        };
                        let title = r.get("title").and_then(text_of).unwrap_or_default();
                        let time_text = r
                            .get("timeDescription")
                            .and_then(text_of)
                            .unwrap_or_default();
                        let start_secs = r
                            .pointer("/onTap/watchEndpoint/startTimeSeconds")
                            .and_then(|v| v.as_f64().or_else(|| v.as_u64().map(|n| n as f64)))
                            .or_else(|| parse_duration_text(&time_text).map(|s| s as f64));
                        if let Some(secs) = start_secs {
                            if !title.trim().is_empty() {
                                let tt = if time_text.is_empty() {
                                    crate::model::format_duration(secs.round() as u64)
                                } else {
                                    time_text
                                };
                                chapters.push(VideoChapter {
                                    title: title.trim().to_string(),
                                    start_secs: secs,
                                    time_text: tt,
                                });
                            }
                        }
                    }
                    if !chapters.is_empty() {
                        break;
                    }
                }
            }
        }
    }

    chapters.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    chapters.dedup_by(|a, b| (a.start_secs - b.start_secs).abs() < 0.5);
    if chapters.len() < 2 {
        chapters.clear();
    }
    chapters
}

pub fn parse_chapters_from_description(desc: &str) -> Vec<VideoChapter> {
    let mut chapters = Vec::new();
    for line in desc.lines() {
        let trimmed = line
            .trim()
            .trim_start_matches(|c: char| c == '-' || c == '•' || c == '*' || c == '▸' || c == '►')
            .trim();
        let Some(first_tok) = trimmed.split_whitespace().next() else {
            continue;
        };
        let cleaned = first_tok.trim_matches(|c| c == '[' || c == ']' || c == '(' || c == ')');
        if let Some(secs) = parse_duration_text(cleaned) {
            let rest = trimmed[first_tok.len()..]
                .trim_start_matches(|c: char| c.is_whitespace() || c == '-' || c == '–' || c == '—' || c == '|' || c == ':')
                .trim();
            if !rest.is_empty() {
                chapters.push(VideoChapter {
                    title: rest.to_string(),
                    start_secs: secs as f64,
                    time_text: cleaned.to_string(),
                });
            }
        }
    }
    chapters.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    chapters.dedup_by(|a, b| (a.start_secs - b.start_secs).abs() < 0.5);
    if chapters.len() < 2 {
        chapters.clear();
    }
    chapters
}

fn find_comments_continuation_in_panels(root: &Value) -> Option<String> {
    let panels = root.get("engagementPanels").and_then(|v| v.as_array())?;
    for panel in panels {
        let Some(eps) = panel.get("engagementPanelSectionListRenderer") else {
            continue;
        };
        let pid = eps
            .get("panelIdentifier")
            .or_else(|| eps.get("targetId"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !pid.contains("comment") {
            continue;
        }
        if let Some(tok) = find_first_continuation_token(eps) {
            return Some(tok);
        }
    }
    None
}

fn find_first_continuation_token(node: &Value) -> Option<String> {
    match node {
        Value::Object(map) => {
            if let Some(tok) = node
                .pointer("/continuationCommand/token")
                .and_then(|v| v.as_str())
            {
                if !tok.is_empty() {
                    return Some(tok.to_string());
                }
            }
            for v in map.values() {
                if let Some(tok) = find_first_continuation_token(v) {
                    return Some(tok);
                }
            }
            None
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(tok) = find_first_continuation_token(item) {
                    return Some(tok);
                }
            }
            None
        }
        _ => None,
    }
}

pub fn parse_comments_response(root: &Value) -> (Option<String>, Option<String>, Vec<VideoComment>) {
    let mut count = None;
    let create_params = find_string_field(root, "createCommentParams");
    let mut comments = Vec::new();
    let mut reply_cont_by_id: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut reply_params_by_id: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut like_action_by_id: std::collections::HashMap<String, (Option<String>, Option<String>)> =
        std::collections::HashMap::new();

    collect_comment_thread_metadata(
        root,
        &mut reply_cont_by_id,
        &mut reply_params_by_id,
        &mut like_action_by_id,
    );

    // 1. Modern YouTube entityBatchUpdate `commentEntityPayload`
    if let Some(muts) = root
        .pointer("/frameworkUpdates/entityBatchUpdate/mutations")
        .and_then(|v| v.as_array())
    {
        for m in muts {
            if let Some(cp) = m.pointer("/payload/commentEntityPayload") {
                let comment_id = cp
                    .pointer("/properties/commentId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let author = cp
                    .pointer("/author/displayName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("User")
                    .to_string();
                let avatar = cp
                    .pointer("/author/avatarThumbnailUrl")
                    .and_then(|v| v.as_str())
                    .map(normalize_url)
                    .or_else(|| cp.pointer("/author/avatar").and_then(best_thumbnail));
                let text = cp
                    .pointer("/properties/content/content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let published = cp
                    .pointer("/properties/publishedTime")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let likes = cp
                    .pointer("/toolbar/likeCountNotliked")
                    .or_else(|| cp.pointer("/toolbar/likeCountA11y"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let replies = cp
                    .pointer("/toolbar/replyCount")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty() && *s != "0")
                    .map(|s| if s == "1" { "1 reply".to_string() } else { format!("{s} replies") });
                let is_hearted = cp.pointer("/toolbar/heartActiveTooltip").is_some();
                let (like_action, dislike_action) = like_action_by_id
                    .get(&comment_id)
                    .cloned()
                    .unwrap_or((None, None));
                let reply_params = reply_params_by_id
                    .get(&comment_id)
                    .cloned()
                    .or_else(|| find_string_field(cp, "createReplyParams"));
                let replies_continuation = reply_cont_by_id.get(&comment_id).cloned();

                if !text.is_empty()
                    && !comments.iter().any(|c: &VideoComment| c.author == author && c.text == text)
                {
                    comments.push(VideoComment {
                        comment_id,
                        author,
                        author_avatar_url: avatar,
                        published_text: published,
                        text,
                        like_count: likes,
                        reply_count: replies,
                        is_pinned: false,
                        is_hearted,
                        is_liked: false,
                        is_disliked: false,
                        like_action,
                        dislike_action,
                        reply_params,
                        replies_continuation,
                        replies: Vec::new(),
                        replies_expanded: false,
                        replies_loading: false,
                    });
                }
            }
        }
    }
    // 2. Classic `commentRenderer` + header count
    collect_legacy_comments(root, &mut count, &mut comments);
    (count, create_params, comments)
}

fn collect_comment_thread_metadata(
    node: &Value,
    reply_cont: &mut std::collections::HashMap<String, String>,
    reply_params: &mut std::collections::HashMap<String, String>,
    like_actions: &mut std::collections::HashMap<String, (Option<String>, Option<String>)>,
) {
    match node {
        Value::Object(map) => {
            if let Some(thread) = map.get("commentThreadRenderer") {
                let cid = thread
                    .pointer("/commentViewModel/commentViewModel/commentId")
                    .or_else(|| thread.pointer("/comment/commentRenderer/commentId"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if !cid.is_empty() {
                    if let Some(tok) = thread
                        .pointer("/replies/commentRepliesRenderer")
                        .and_then(find_first_continuation_token)
                    {
                        reply_cont.insert(cid.clone(), tok);
                    }
                    if let Some(rp) = find_string_field(thread, "createReplyParams") {
                        reply_params.insert(cid.clone(), rp);
                    }
                }
            }
            if let Some(st) = map.get("engagementToolbarStateEntityPayload") {
                if let Some(key) = st.get("key").and_then(|v| v.as_str()) {
                    let like = st
                        .pointer("/likeCommand/performCommentActionEndpoint/action")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let dislike = st
                        .pointer("/dislikeCommand/performCommentActionEndpoint/action")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if like.is_some() || dislike.is_some() {
                        like_actions.insert(key.to_string(), (like, dislike));
                    }
                }
            }
            for v in map.values() {
                collect_comment_thread_metadata(v, reply_cont, reply_params, like_actions);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_comment_thread_metadata(item, reply_cont, reply_params, like_actions);
            }
        }
        _ => {}
    }
}

pub fn parse_live_chat_response(
    root: &Value,
) -> (Option<String>, Option<String>, Vec<LiveChatMessage>) {
    let mut next_cont = None;
    if let Some(conts) = root
        .pointer("/continuationContents/liveChatContinuation/continuations")
        .and_then(|v| v.as_array())
    {
        for c in conts {
            for key in [
                "invalidationContinuationData",
                "timedContinuationData",
                "reloadContinuationData",
            ] {
                if let Some(tok) = c
                    .get(key)
                    .and_then(|d| d.get("continuation"))
                    .and_then(|v| v.as_str())
                {
                    if !tok.is_empty() {
                        next_cont = Some(tok.to_string());
                        break;
                    }
                }
            }
            if next_cont.is_some() {
                break;
            }
        }
    }
    let send_params = root
        .pointer("/continuationContents/liveChatContinuation/actionPanel/liveChatMessageInputRenderer/sendButton/buttonRenderer/serviceEndpoint/sendLiveChatMessageEndpoint/params")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            root.pointer("/continuationContents/liveChatContinuation/actionPanel")
                .and_then(|ap| find_string_field(ap, "params"))
        });

    let mut msgs = Vec::new();
    if let Some(actions) = root
        .pointer("/continuationContents/liveChatContinuation/actions")
        .and_then(|v| v.as_array())
    {
        for act in actions {
            let item = act
                .pointer("/addChatItemAction/item")
                .or_else(|| act.pointer("/replayChatItemAction/actions/0/addChatItemAction/item"));
            let Some(item) = item else { continue };

            if let Some(r) = item
                .get("liveChatTextMessageRenderer")
                .or_else(|| item.get("liveChatPaidMessageRenderer"))
            {
                let id = r
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let author = r
                    .get("authorName")
                    .and_then(text_of)
                    .unwrap_or_else(|| "Viewer".into());
                let avatar = r.get("authorPhoto").and_then(best_thumbnail);
                let text = r.get("message").and_then(text_of).unwrap_or_default();
                let timestamp_text = r.get("timestampText").and_then(text_of).unwrap_or_default();
                let superchat_amount = r.get("purchaseAmountText").and_then(text_of);

                let mut is_owner = false;
                let mut is_moderator = false;
                let mut is_member = false;
                if let Some(badges) = r.get("authorBadges").and_then(|v| v.as_array()) {
                    for b in badges {
                        let s = b.to_string().to_ascii_lowercase();
                        if s.contains("owner") {
                            is_owner = true;
                        } else if s.contains("moderator") {
                            is_moderator = true;
                        } else if s.contains("member") {
                            is_member = true;
                        }
                    }
                }
                if !text.is_empty() || superchat_amount.is_some() {
                    msgs.push(LiveChatMessage {
                        id,
                        author,
                        author_avatar_url: avatar,
                        text,
                        timestamp_text,
                        is_owner,
                        is_moderator,
                        is_member,
                        superchat_amount,
                    });
                }
            }
        }
    }
    (next_cont, send_params, msgs)
}

fn collect_legacy_comments(
    node: &Value,
    count: &mut Option<String>,
    comments: &mut Vec<VideoComment>,
) {
    match node {
        Value::Object(map) => {
            if count.is_none() {
                if let Some(hdr) = map.get("commentsHeaderRenderer") {
                    *count = hdr
                        .get("countText")
                        .and_then(text_of)
                        .or_else(|| hdr.get("commentsCount").and_then(text_of));
                }
            }
            if let Some(cr) = map.get("commentRenderer") {
                if let Some(text) = cr.get("contentText").and_then(text_of) {
                    let author = cr
                        .get("authorText")
                        .and_then(text_of)
                        .unwrap_or_else(|| "User".into());
                    let avatar = cr.get("authorThumbnail").and_then(best_thumbnail);
                    let published = cr
                        .get("publishedTimeText")
                        .and_then(text_of)
                        .unwrap_or_default();
                    let likes = cr.get("voteCount").and_then(text_of).unwrap_or_default();
                    let is_pinned = cr.get("pinnedCommentBadge").is_some();
                    if !comments.iter().any(|c| c.text == text && c.author == author) {
                        let comment_id = cr
                            .get("commentId")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        comments.push(VideoComment {
                            comment_id,
                            author,
                            author_avatar_url: avatar,
                            published_text: published,
                            text,
                            like_count: likes,
                            reply_count: None,
                            is_pinned,
                            is_hearted: false,
                            is_liked: false,
                            is_disliked: false,
                            like_action: None,
                            dislike_action: None,
                            reply_params: find_string_field(cr, "createReplyParams"),
                            replies_continuation: None,
                            replies: Vec::new(),
                            replies_expanded: false,
                            replies_loading: false,
                        });
                    }
                }
                return;
            }
            for v in map.values() {
                collect_legacy_comments(v, count, comments);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_legacy_comments(item, count, comments);
            }
        }
        _ => {}
    }
}

pub fn parse_channel_page(
    channel_id: &str,
    active_tab: ChannelTabKind,
    root: &Value,
) -> ChannelInfo {
    let mut name = "Channel".to_string();
    let mut handle = None;
    let mut subscriber_count = None;
    let mut video_count = None;
    let mut description = None;
    let mut links_text = None;
    let mut avatar_url = None;
    let mut banner_url = None;
    let mut is_subscribed = false;

    if let Some(hdr) = root.pointer("/header/pageHeaderRenderer") {
        if let Some(t) = hdr.pointer("/pageTitle").and_then(|v| v.as_str()) {
            name = t.to_string();
        }
        if let Some(vm) = hdr.pointer("/content/pageHeaderViewModel") {
            if let Some(t) = vm
                .pointer("/title/dynamicTextViewModel/text/content")
                .and_then(|v| v.as_str())
            {
                name = t.to_string();
            }
            avatar_url = vm
                .pointer("/image/decoratedAvatarViewModel/avatar/avatarViewModel/image")
                .and_then(best_thumbnail);
            banner_url = vm
                .pointer("/banner/imageBannerViewModel/image")
                .and_then(best_thumbnail);
            description = vm
                .pointer("/description/descriptionPreviewViewModel/description/content")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            links_text = vm
                .pointer("/attribution/attributionViewModel/text/content")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if let Some(rows) = vm
                .pointer("/metadata/contentMetadataViewModel/metadataRows")
                .and_then(|v| v.as_array())
            {
                for row in rows {
                    if let Some(parts) = row.get("metadataParts").and_then(|p| p.as_array()) {
                        for part in parts {
                            if let Some(txt) = part.pointer("/text/content").and_then(|t| t.as_str()) {
                                if txt.starts_with('@') {
                                    handle = Some(txt.to_string());
                                } else if txt.to_ascii_lowercase().contains("subscriber") {
                                    subscriber_count = Some(txt.to_string());
                                } else if txt.to_ascii_lowercase().contains("video") {
                                    video_count = Some(txt.to_string());
                                }
                            }
                        }
                    }
                }
            }
            // Check subscription state inside actions
            if let Some(actions) = vm.pointer("/actions/flexibleActionsViewModel/actionsRows").and_then(|a| a.as_array()) {
                for row in actions {
                    let s = row.to_string();
                    if s.contains("\"isSubscribed\":true") || s.contains("\"Subscribed\"") {
                        is_subscribed = true;
                    }
                }
            }
        }
    } else if let Some(c4) = root.pointer("/header/c4TabbedHeaderRenderer") {
        if let Some(t) = c4.get("title").and_then(|v| v.as_str()) {
            name = t.to_string();
        }
        avatar_url = c4.get("avatar").and_then(best_thumbnail);
        banner_url = c4.get("banner").and_then(best_thumbnail);
        subscriber_count = c4.get("subscriberCountText").and_then(text_of);
        is_subscribed = c4
            .pointer("/subscribeButton/subscribeButtonRenderer/subscribed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    }

    // Parse all Channel Tabs (`Home`, `Videos`, `Shorts`, `Live`, `Playlists`, `Posts`) + exact Innertube params!
    let mut tabs = Vec::new();
    let mut selected_tab_node: Option<&Value> = None;
    if let Some(tab_arr) = root
        .pointer("/contents/twoColumnBrowseResultsRenderer/tabs")
        .and_then(|v| v.as_array())
    {
        for t in tab_arr {
            if let Some(tr) = t.get("tabRenderer") {
                let title = tr
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let selected = tr.get("selected").and_then(|v| v.as_bool()).unwrap_or(false);
                if selected {
                    selected_tab_node = tr.get("content");
                }
                if let Some(kind) = ChannelTabKind::from_title(&title) {
                    let params = tr
                        .pointer("/endpoint/browseEndpoint/params")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if !tabs.iter().any(|existing: &ChannelTabInfo| existing.kind == kind) {
                        tabs.push(ChannelTabInfo {
                            kind,
                            title,
                            params,
                            selected,
                        });
                    }
                }
            }
        }
    }
    if tabs.is_empty() {
        for kind in [
            ChannelTabKind::Home,
            ChannelTabKind::Videos,
            ChannelTabKind::Live,
            ChannelTabKind::Playlists,
            ChannelTabKind::Posts,
        ] {
            tabs.push(ChannelTabInfo {
                kind,
                title: kind.label().to_string(),
                params: None,
                selected: kind == active_tab,
            });
        }
    }

    let tab_root = selected_tab_node.unwrap_or(root);
    let mut sort_chips = Vec::new();
    collect_chips_recursive(tab_root, &mut sort_chips);

    let mut home_shelves = Vec::new();
    let mut videos = Vec::new();
    let mut shorts = Vec::new();
    let mut live_videos = Vec::new();
    let mut playlists = Vec::new();
    let mut posts = Vec::new();
    let mut search_results = Vec::new();

    match active_tab {
        ChannelTabKind::Home => {
            collect_channel_shelves(tab_root, &name, avatar_url.as_deref(), &mut home_shelves);
            for sh in &home_shelves {
                for v in &sh.videos {
                    if !videos.iter().any(|e: &VideoItem| e.video_id == v.video_id) {
                        videos.push(v.clone());
                    }
                }
            }
            if home_shelves.is_empty() {
                let mut _c = None;
                collect_videos_and_shorts_recursive(tab_root, &mut videos, &mut shorts, &mut _c);
            }
        }
        ChannelTabKind::Videos => {
            let mut _c = None;
            collect_videos_and_shorts_recursive(tab_root, &mut videos, &mut shorts, &mut _c);
            for v in &mut videos {
                if v.channel_name == "YouTube" || v.channel_name.is_empty() {
                    v.channel_name = name.clone();
                }
                if v.channel_avatar_url.is_none() {
                    v.channel_avatar_url = avatar_url.clone();
                }
            }
        }
        ChannelTabKind::Shorts => {
            let mut _c = None;
            collect_videos_and_shorts_recursive(tab_root, &mut videos, &mut shorts, &mut _c);
            for v in videos.drain(..) {
                if !shorts.iter().any(|s| s.video_id == v.video_id) {
                    shorts.push(v);
                }
            }
        }
        ChannelTabKind::Live => {
            let mut _c = None;
            collect_videos_and_shorts_recursive(tab_root, &mut live_videos, &mut shorts, &mut _c);
        }
        ChannelTabKind::Playlists => {
            collect_channel_playlists(tab_root, &mut playlists);
        }
        ChannelTabKind::Posts => {
            collect_channel_posts(tab_root, &name, avatar_url.as_deref(), &mut posts);
        }
        ChannelTabKind::Search => {
            let mut _c = None;
            collect_videos_and_shorts_recursive(tab_root, &mut search_results, &mut shorts, &mut _c);
        }
    }

    ChannelInfo {
        channel_id: channel_id.to_string(),
        name,
        handle,
        subscriber_count,
        video_count,
        description,
        links_text,
        avatar_url,
        banner_url,
        is_subscribed,
        tabs,
        active_tab,
        sort_chips,
        home_shelves,
        videos,
        shorts,
        live_videos,
        playlists,
        posts,
        search_results,
    }
}

fn collect_channel_shelves(
    node: &Value,
    ch_name: &str,
    ch_avatar: Option<&str>,
    shelves: &mut Vec<ChannelShelf>,
) {
    match node {
        Value::Object(map) => {
            if let Some(sh) = map.get("shelfRenderer").or_else(|| map.get("richShelfRenderer")) {
                let title = sh
                    .get("title")
                    .and_then(text_of)
                    .unwrap_or_else(|| "Videos".to_string());
                let play_all = sh
                    .pointer("/playAllButton/buttonRenderer/navigationEndpoint/watchEndpoint/playlistId")
                    .or_else(|| sh.pointer("/endpoint/browseEndpoint/browseId"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());

                let mut videos = Vec::new();
                let mut _shorts = Vec::new();
                let mut _c = None;
                let mut channels = Vec::new();
                let mut posts = Vec::new();
                let mut playlists = Vec::new();

                collect_featured_channels(sh, &mut channels);
                collect_channel_posts(sh, ch_name, ch_avatar, &mut posts);
                collect_channel_playlists(sh, &mut playlists);
                if channels.is_empty() && posts.is_empty() && playlists.is_empty() {
                    collect_videos_and_shorts_recursive(sh, &mut videos, &mut _shorts, &mut _c);
                    for v in &mut videos {
                        if v.channel_name == "YouTube" || v.channel_name.is_empty() {
                            v.channel_name = ch_name.to_string();
                        }
                        if v.channel_avatar_url.is_none() {
                            v.channel_avatar_url = ch_avatar.map(|s| s.to_string());
                        }
                    }
                }

                if !videos.is_empty() || !channels.is_empty() || !posts.is_empty() || !playlists.is_empty() {
                    shelves.push(ChannelShelf {
                        title,
                        play_all_playlist_id: play_all,
                        videos,
                        channels,
                        posts,
                        playlists,
                    });
                }
                return;
            }
            for v in map.values() {
                collect_channel_shelves(v, ch_name, ch_avatar, shelves);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_channel_shelves(item, ch_name, ch_avatar, shelves);
            }
        }
        _ => {}
    }
}

fn collect_featured_channels(node: &Value, out: &mut Vec<FeaturedChannel>) {
    match node {
        Value::Object(map) => {
            if let Some(gc) = map.get("gridChannelRenderer").or_else(|| map.get("channelRenderer")) {
                if let Some(cid) = gc.get("channelId").and_then(|v| v.as_str()) {
                    let name = gc
                        .get("title")
                        .and_then(text_of)
                        .unwrap_or_else(|| "Channel".to_string());
                    let subs = gc.get("subscriberCountText").and_then(text_of);
                    let av = gc.get("thumbnail").and_then(best_thumbnail);
                    let is_sub = gc
                        .pointer("/subscribeButton/subscribeButtonRenderer/subscribed")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if !out.iter().any(|c| c.channel_id == cid) {
                        out.push(FeaturedChannel {
                            channel_id: cid.to_string(),
                            name,
                            subscriber_count: subs,
                            avatar_url: av,
                            is_subscribed: is_sub,
                        });
                    }
                }
                return;
            }
            for v in map.values() {
                collect_featured_channels(v, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_featured_channels(item, out);
            }
        }
        _ => {}
    }
}

fn collect_channel_playlists(node: &Value, out: &mut Vec<ChannelPlaylistCard>) {
    match node {
        Value::Object(map) => {
            // Classic gridPlaylistRenderer / playlistRenderer
            if let Some(pl) = map.get("gridPlaylistRenderer").or_else(|| map.get("playlistRenderer")) {
                if let Some(pid) = pl.get("playlistId").and_then(|v| v.as_str()) {
                    let title = pl
                        .get("title")
                        .and_then(text_of)
                        .unwrap_or_else(|| "Playlist".to_string());
                    let count = pl
                        .get("videoCountText")
                        .and_then(text_of)
                        .or_else(|| {
                            pl.get("videoCount")
                                .and_then(|v| v.as_str())
                                .map(|s| format!("{s} videos"))
                        })
                        .unwrap_or_else(|| "Playlist".to_string());
                    let thumb = pl
                        .get("thumbnail")
                        .and_then(best_thumbnail)
                        .or_else(|| pl.pointer("/thumbnails/0").and_then(best_thumbnail));
                    let updated = pl.get("publishedTimeText").and_then(text_of);
                    if !out.iter().any(|p| p.playlist_id == pid) {
                        out.push(ChannelPlaylistCard {
                            playlist_id: pid.to_string(),
                            title,
                            video_count_text: count,
                            thumbnail_url: thumb,
                            updated_text: updated,
                        });
                    }
                }
                return;
            }
            // Modern 2025/2026 lockupViewModel for Playlists!
            if let Some(lvm) = map.get("lockupViewModel") {
                if lvm.get("contentType").and_then(|v| v.as_str()) == Some("LOCKUP_CONTENT_TYPE_PLAYLIST") {
                    if let Some(pid) = lvm.get("contentId").and_then(|v| v.as_str()) {
                        let title = lvm
                            .pointer("/metadata/lockupMetadataViewModel/title/content")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Playlist")
                            .to_string();
                        let thumb = lvm
                            .pointer("/contentImage/collectionThumbnailViewModel/primaryThumbnail/thumbnailViewModel/image")
                            .or_else(|| lvm.pointer("/contentImage/thumbnailViewModel/image"))
                            .and_then(best_thumbnail);
                        let count = find_badge_text_in_value(lvm).unwrap_or_else(|| "Playlist".to_string());
                        if !out.iter().any(|p| p.playlist_id == pid) {
                            out.push(ChannelPlaylistCard {
                                playlist_id: pid.to_string(),
                                title,
                                video_count_text: count,
                                thumbnail_url: thumb,
                                updated_text: None,
                            });
                        }
                    }
                    return;
                }
            }
            for v in map.values() {
                collect_channel_playlists(v, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_channel_playlists(item, out);
            }
        }
        _ => {}
    }
}

fn find_badge_text_in_value(node: &Value) -> Option<String> {
    match node {
        Value::Object(map) => {
            if let Some(tb) = map.get("thumbnailBadgeViewModel") {
                if let Some(t) = tb.get("text").and_then(|v| v.as_str()) {
                    if !t.is_empty() {
                        return Some(t.to_string());
                    }
                }
            }
            for v in map.values() {
                if let Some(found) = find_badge_text_in_value(v) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_badge_text_in_value(item) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn collect_channel_posts(
    node: &Value,
    fallback_author: &str,
    fallback_avatar: Option<&str>,
    out: &mut Vec<ChannelPost>,
) {
    match node {
        Value::Object(map) => {
            if let Some(bp) = map.get("backstagePostRenderer").or_else(|| map.get("postRenderer")) {
                let post_id = bp
                    .get("postId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let author = bp
                    .get("authorText")
                    .and_then(text_of)
                    .unwrap_or_else(|| fallback_author.to_string());
                let avatar = bp
                    .get("authorThumbnail")
                    .and_then(best_thumbnail)
                    .or_else(|| fallback_avatar.map(|s| s.to_string()));
                let published = bp
                    .get("publishedTimeText")
                    .and_then(text_of)
                    .unwrap_or_default();
                let text = bp
                    .get("contentText")
                    .and_then(text_of)
                    .unwrap_or_default();
                let image_url = bp
                    .pointer("/backstageAttachment/backstageImageRenderer/image")
                    .and_then(best_thumbnail)
                    .or_else(|| {
                        bp.pointer("/backstageAttachment/postMultiImageRenderer/images/0/backstageImageRenderer/image")
                            .and_then(best_thumbnail)
                    })
                    .or_else(|| {
                        bp.pointer("/backstageAttachment/videoRenderer/thumbnail")
                            .and_then(best_thumbnail)
                    });
                let like_count = bp
                    .get("voteCount")
                    .and_then(text_of)
                    .unwrap_or_default();
                let comment_count = bp
                    .pointer("/actionButtons/commentActionButtonsRenderer/replyButton/buttonRenderer/text")
                    .and_then(text_of)
                    .unwrap_or_default();
                let mut poll_choices = Vec::new();
                if let Some(choices) = bp
                    .pointer("/backstageAttachment/pollRenderer/choices")
                    .and_then(|v| v.as_array())
                {
                    for ch in choices {
                        if let Some(t) = ch.get("text").and_then(text_of) {
                            poll_choices.push(t);
                        }
                    }
                }
                if !text.is_empty() || image_url.is_some() || !poll_choices.is_empty() {
                    if post_id.is_empty() || !out.iter().any(|p| p.post_id == post_id) {
                        out.push(ChannelPost {
                            post_id,
                            author,
                            author_avatar_url: avatar,
                            published_text: published,
                            text,
                            image_url,
                            like_count,
                            comment_count,
                            poll_choices,
                        });
                    }
                }
                return;
            }
            for v in map.values() {
                collect_channel_posts(v, fallback_author, fallback_avatar, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_channel_posts(item, fallback_author, fallback_avatar, out);
            }
        }
        _ => {}
    }
}

pub fn parse_playlist_page(playlist_id: &str, root: &Value) -> PlaylistPageData {
    let hdr = root
        .pointer("/header/playlistHeaderRenderer")
        .or_else(|| root.pointer("/header/pageHeaderRenderer"));
    let title = hdr
        .and_then(|h| h.get("title").and_then(text_of).or_else(|| h.get("pageTitle").and_then(|v| v.as_str()).map(|s| s.to_string())))
        .unwrap_or_else(|| "Playlist".to_string());
    let channel_name = hdr
        .and_then(|h| h.get("ownerText").and_then(text_of))
        .unwrap_or_else(|| "YouTube".to_string());
    let channel_id = hdr
        .and_then(|h| h.pointer("/ownerText/runs/0/navigationEndpoint/browseEndpoint/browseId"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let stats_text = hdr
        .and_then(|h| h.get("numVideosText").and_then(text_of))
        .unwrap_or_default();
    let thumbnail_url = hdr
        .and_then(|h| h.pointer("/playlistHeaderBanner/heroPlaylistThumbnailRenderer/thumbnail"))
        .and_then(best_thumbnail);

    let mut videos = Vec::new();
    let mut _shorts = Vec::new();
    let mut _c = None;
    collect_videos_and_shorts_recursive(root, &mut videos, &mut _shorts, &mut _c);

    PlaylistPageData {
        playlist_id: playlist_id.to_string(),
        title,
        channel_name,
        channel_id,
        stats_text,
        thumbnail_url: thumbnail_url.or_else(|| videos.first().and_then(|v| v.thumbnail_url.clone())),
        videos,
    }
}

pub fn parse_account_menu(root: &Value, auth_user_index: u8) -> Option<AccountInfo> {
    let mut name = None;
    let mut handle = None;
    let mut email = None;
    let mut avatar_url = None;

    fn walk(
        v: &Value,
        name: &mut Option<String>,
        handle: &mut Option<String>,
        email: &mut Option<String>,
        avatar: &mut Option<String>,
    ) {
        match v {
            Value::Object(map) => {
                if let Some(hdr) = map.get("activeAccountHeaderRenderer") {
                    *name = hdr.get("accountName").and_then(text_of);
                    *handle = hdr.get("channelHandle").and_then(text_of);
                    *email = hdr.get("email").and_then(text_of);
                    *avatar = hdr.get("accountPhoto").and_then(best_thumbnail);
                    return;
                }
                for val in map.values() {
                    walk(val, name, handle, email, avatar);
                }
            }
            Value::Array(arr) => {
                for val in arr {
                    walk(val, name, handle, email, avatar);
                }
            }
            _ => {}
        }
    }

    walk(root, &mut name, &mut handle, &mut email, &mut avatar_url);
    Some(AccountInfo {
        name: name?,
        handle,
        email,
        avatar_url,
        auth_user_index,
    })
}

pub fn parse_guide_subscriptions(root: &Value) -> Vec<SubscriptionChannel> {
    let mut subs = Vec::new();
    fn walk(v: &Value, subs: &mut Vec<SubscriptionChannel>) {
        match v {
            Value::Object(map) => {
                if let Some(ge) = map.get("guideEntryRenderer") {
                    if let Some(cid) = ge
                        .pointer("/navigationEndpoint/browseEndpoint/browseId")
                        .and_then(|x| x.as_str())
                    {
                        if cid.starts_with("UC") {
                            let name = ge
                                .get("formattedTitle")
                                .and_then(text_of)
                                .unwrap_or_else(|| "Channel".to_string());
                            let avatar = ge.get("thumbnail").and_then(best_thumbnail);
                            let has_new = ge
                                .pointer("/badges/liveBroadcasting")
                                .and_then(|b| b.as_bool())
                                .unwrap_or(false)
                                || ge.get("presentationStyle").and_then(|s| s.as_str())
                                    == Some("GUIDE_ENTRY_PRESENTATION_STYLE_NEW_CONTENT");
                            if !subs.iter().any(|s| s.channel_id == cid) {
                                subs.push(SubscriptionChannel {
                                    channel_id: cid.to_string(),
                                    name,
                                    avatar_url: avatar,
                                    has_new_content: has_new,
                                    subscriber_count: None,
                                    description: None,
                                });
                            }
                        }
                    }
                }
                for val in map.values() {
                    walk(val, subs);
                }
            }
            Value::Array(arr) => {
                for val in arr {
                    walk(val, subs);
                }
            }
            _ => {}
        }
    }
    walk(root, &mut subs);
    subs
}

#[cfg(test)]
mod home_feed_filter_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn home_feed_excludes_breaking_news_shelves_and_ads_while_keeping_shorts_and_recs() {
        let root = json!({
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "richGridRenderer": {
                                    "contents": [
                                        {
                                            "richItemRenderer": {
                                                "content": {
                                                    "videoRenderer": {
                                                        "videoId": "recVid00001",
                                                        "title": { "simpleText": "DougDoug Video" },
                                                        "ownerText": { "runs": [{ "text": "DougDougDoug" }] }
                                                    }
                                                }
                                            }
                                        },
                                        {
                                            "richItemRenderer": {
                                                "content": {
                                                    "adSlotRenderer": {
                                                        "videoRenderer": {
                                                            "videoId": "adVid000001",
                                                            "title": { "simpleText": "Sponsored Ad" }
                                                        }
                                                    }
                                                }
                                            }
                                        },
                                        {
                                            "richSectionRenderer": {
                                                "content": {
                                                    "richShelfRenderer": {
                                                        "title": { "simpleText": "Breaking news" },
                                                        "contents": [
                                                            {
                                                                "richItemRenderer": {
                                                                    "content": {
                                                                        "videoRenderer": {
                                                                            "videoId": "newsVid0001",
                                                                            "title": { "simpleText": "Breaking News Clip" }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                }
                                            }
                                        },
                                        {
                                            "richSectionRenderer": {
                                                "content": {
                                                    "richShelfRenderer": {
                                                        "title": { "simpleText": "Shorts" },
                                                        "contents": [
                                                            {
                                                                "richItemRenderer": {
                                                                    "content": {
                                                                        "shortsLockupViewModel": {
                                                                            "onTap": { "innertubeCommand": { "reelWatchEndpoint": { "videoId": "shortVid001" } } },
                                                                            "overlayMetadata": { "primaryText": { "content": "Funny Short" } }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                }
                                            }
                                        },
                                        {
                                            "richItemRenderer": {
                                                "content": {
                                                    "videoRenderer": {
                                                        "videoId": "recVid00002",
                                                        "title": { "simpleText": "HollowBeing HOI4" },
                                                        "ownerText": { "runs": [{ "text": "HollowBeing" }] }
                                                    }
                                                }
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }]
                }
            }
        });

        let feed = parse_home_feed(&root);
        let ids: Vec<&str> = feed.videos.iter().map(|v| v.video_id.as_str()).collect();
        assert_eq!(ids, vec!["recVid00001", "recVid00002"]);
        assert_eq!(feed.shorts.len(), 1);
        assert_eq!(feed.shorts[0].video_id, "shortVid001");
    }

    #[test]
    fn parses_structured_and_description_chapters() {
        let root = serde_json::json!({
            "playerOverlays": {
                "playerOverlayRenderer": {
                    "decoratedPlayerBarRenderer": {
                        "decoratedPlayerBarRenderer": {
                            "playerBar": {
                                "multiMarkersPlayerBarRenderer": {
                                    "markersMap": [{
                                        "key": "DESCRIPTION_CHAPTERS",
                                        "value": {
                                            "chapters": [
                                                { "chapterRenderer": { "title": { "simpleText": "Intro" }, "timeRangeStartMillis": 0 } },
                                                { "chapterRenderer": { "title": { "simpleText": "Main Build" }, "timeRangeStartMillis": 84000 } },
                                                { "chapterRenderer": { "title": { "simpleText": "Benchmarks" }, "timeRangeStartMillis": 312000 } }
                                            ]
                                        }
                                    }]
                                }
                            }
                        }
                    }
                }
            }
        });
        let ch = parse_chapters_from_next_json(&root);
        assert_eq!(ch.len(), 3);
        assert_eq!(ch[0].title, "Intro");
        assert_eq!(ch[1].title, "Main Build");
        assert_eq!(ch[1].start_secs as u64, 84);
        assert_eq!(ch[2].time_text, "5:12");

        let desc_ch = parse_chapters_from_description("- (0:00) Opening\n• [2:15] Deep Dive\n");
        assert_eq!(desc_ch.len(), 2);
        assert_eq!(desc_ch[0].title, "Opening");
        assert_eq!(desc_ch[1].start_secs as u64, 135);
    }
}
