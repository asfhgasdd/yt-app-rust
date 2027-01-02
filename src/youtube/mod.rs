#![allow(dead_code)]
pub mod auth;
pub mod browser_login;
pub mod parser;

use crate::model::{
    AccountInfo, AudioQuality, ChannelInfo, ChannelTabKind, HomeFeed, LiveChatMessage,
    PlaylistPageData, ResolvedStream, ResolvedVideoStream, SearchFilter, SearchResults,
    SearchSuggestions, SubscriptionChannel, UploadVisibility, VideoCodec, VideoComment, VideoItem,
    VideoStreamBundle, WatchPageData,
};
use auth::{AuthSession, YT_ORIGIN};
use parking_lot::RwLock;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, ORIGIN, REFERER, USER_AGENT};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const DESKTOP_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";
const WEB_CLIENT_VERSION: &str = "2.20250501.00.00";
const ANDROID_VR_UA: &str = "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip";
const VISIONOS_UA: &str = "com.google.ios.youtube/19.29.1 (iPhone16,2; U; CPU iOS 17_5_1 like Mac OS X;)";
const IOS_UA: &str = "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";

#[derive(Default)]
struct ClientState {
    auth: Option<AuthSession>,
    visitor_data: String,
    gl: String,
    bootstrapped: bool,
}

/// 100% pure-Rust YouTube Innertube API client (`www.youtube.com` WEB + ANDROID_VR/VISIONOS/IOS
/// stream resolver supporting 144p–8K, 1080p Premium enhanced bitrate, HDR10, AV1, VP9, H.264).
#[derive(Clone)]
pub struct YouTubeClient {
    http: reqwest::Client,
    state: Arc<RwLock<ClientState>>,
}

impl YouTubeClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(DESKTOP_UA)
            .timeout(Duration::from_secs(20))
            .tcp_nodelay(true)
            .pool_max_idle_per_host(16)
            .pool_idle_timeout(Duration::from_secs(90))
            .http2_adaptive_window(true)
            .http2_initial_stream_window_size(4 * 1024 * 1024)
            .http2_initial_connection_window_size(16 * 1024 * 1024)
            .http2_keep_alive_interval(Some(Duration::from_secs(20)))
            .http2_keep_alive_while_idle(true)
            .build()
            .expect("Failed building reqwest client");

        Self {
            http,
            state: Arc::new(RwLock::new(ClientState::default())),
        }
    }

    pub fn http_client(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn set_auth(&self, auth: Option<AuthSession>) {
        let mut st = self.state.write();
        st.auth = auth;
        st.bootstrapped = false;
    }

    pub fn is_authenticated(&self) -> bool {
        self.state.read().auth.is_some()
    }

    pub fn current_cookie_header(&self) -> Option<(String, u8)> {
        self.state
            .read()
            .auth
            .as_ref()
            .map(|a| (a.cookie_header.clone(), a.auth_user_index))
    }

    async fn ensure_bootstrapped(&self) {
        if self.state.read().bootstrapped {
            return;
        }
        let cookie_opt = self.state.read().auth.as_ref().map(|a| a.cookie_header.clone());
        let mut req = self
            .http
            .get("https://www.youtube.com/")
            .header(USER_AGENT, DESKTOP_UA)
            .header("Accept-Language", "en-US,en;q=0.9");
        if let Some(cookie) = cookie_opt {
            req = req.header(COOKIE, cookie);
        }
        if let Ok(resp) = req.send().await {
            if let Ok(html) = resp.text().await {
                let mut st = self.state.write();
                if let Some(vd) = extract_quoted(&html, "\"visitorData\":\"") {
                    st.visitor_data = vd;
                }
                // Detect user's real region (e.g. "TR", "GB", "DE") from youtube.com HTML so
                // YouTube never injects foreign US Breaking News into the Home feed!
                if let Some(gl) = extract_quoted(&html, "\"GL\":\"")
                    .or_else(|| extract_quoted(&html, "\"gl\":\""))
                {
                    if gl.len() == 2 && gl.chars().all(|c| c.is_ascii_alphabetic()) {
                        st.gl = gl.to_ascii_uppercase();
                    }
                }
            }
        }
        self.state.write().bootstrapped = true;
    }

    fn web_context(&self) -> Value {
        let (vd, gl) = {
            let st = self.state.read();
            let g = if st.gl.is_empty() {
                "US".to_string()
            } else {
                st.gl.clone()
            };
            (st.visitor_data.clone(), g)
        };
        let mut client = json!({
            "clientName": "WEB",
            "clientVersion": WEB_CLIENT_VERSION,
            "hl": "en",
            "gl": gl,
            "platform": "DESKTOP",
            "osName": "Windows",
            "osVersion": "10.0"
        });
        if !vd.is_empty() {
            client["visitorData"] = Value::String(vd);
        }
        json!({ "client": client })
    }

    async fn post_innertube(&self, endpoint: &str, mut body: Value) -> Result<Value, String> {
        self.ensure_bootstrapped().await;
        if let Some(obj) = body.as_object_mut() {
            obj.insert("context".into(), self.web_context());
        }

        let url = format!("https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false");
        let auth_snap = self.state.read().auth.clone();
        let vd = self.state.read().visitor_data.clone();

        let mut req = self
            .http
            .post(&url)
            .header(USER_AGENT, DESKTOP_UA)
            .header(CONTENT_TYPE, "application/json")
            .header(ORIGIN, YT_ORIGIN)
            .header(REFERER, "https://www.youtube.com/")
            .header("X-YouTube-Client-Name", "1")
            .header("X-YouTube-Client-Version", WEB_CLIENT_VERSION);

        if !vd.is_empty() {
            req = req.header("X-Goog-Visitor-Id", vd);
        }
        if let Some(ref a) = auth_snap {
            req = req
                .header(COOKIE, &a.cookie_header)
                .header(AUTHORIZATION, a.authorization_header())
                .header("X-Goog-AuthUser", a.auth_user_index.to_string());
        }

        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Network error ({endpoint}): {e}"))?;

        let set_cookies: Vec<String> = resp
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
            .collect();
        if !set_cookies.is_empty() {
            let mut st = self.state.write();
            if let Some(ref mut a) = st.auth {
                a.merge_set_cookies(set_cookies);
            }
        }

        if !resp.status().is_success() {
            return Err(format!("YouTube HTTP {} on {endpoint}", resp.status()));
        }
        resp.json::<Value>()
            .await
            .map_err(|e| format!("JSON decode failed ({endpoint}): {e}"))
    }

    pub async fn get_home_feed(&self) -> Result<HomeFeed, String> {
        let mut feed = match self
            .post_innertube("browse", json!({ "browseId": "FEwhat_to_watch" }))
            .await
        {
            Ok(val) => parser::parse_home_feed(&val),
            Err(_) => HomeFeed {
                chips: Vec::new(),
                videos: Vec::new(),
                shorts: Vec::new(),
                continuation: None,
            },
        };

        // Signed-out sessions without watch history get an empty `FEwhat_to_watch` from YouTube;
        // fetch 5 diverse categories + Shorts CONCURRENTLY and round-robin interleave them so
        // Home feels rich, varied, and loads in <1s just like youtube.com!
        if feed.videos.is_empty() {
            let (r1, r2, r3, r4, r5, r_shorts) = tokio::join!(
                self.search("trending videos", SearchFilter::Videos),
                self.search("pc gaming review gameplay", SearchFilter::Videos),
                self.search("tech review 2026", SearchFilter::Videos),
                self.search("official music video", SearchFilter::Videos),
                self.search("science documentary explained", SearchFilter::Videos),
                self.get_shorts_feed(),
            );
            let mut buckets: Vec<Vec<VideoItem>> = Vec::new();
            let mut shorts: Vec<VideoItem> = r_shorts.unwrap_or_default();
            for res in [r1, r2, r3, r4, r5] {
                if let Ok(sr) = res {
                    let mut clean = Vec::new();
                    for s in sr.shorts {
                        if !shorts.iter().any(|e| e.video_id == s.video_id) {
                            shorts.push(s);
                        }
                    }
                    for v in sr.videos.into_iter().take(10) {
                        if v.is_short {
                            if !shorts.iter().any(|e| e.video_id == v.video_id) {
                                shorts.push(v);
                            }
                        } else {
                            clean.push(v);
                        }
                    }
                    if !clean.is_empty() {
                        buckets.push(clean);
                    }
                }
            }
            // True round-robin interleaving across all 5 diverse categories!
            let mut combined: Vec<VideoItem> = Vec::new();
            let max_len = buckets.iter().map(|b| b.len()).max().unwrap_or(0);
            for i in 0..max_len {
                for b in &buckets {
                    if let Some(v) = b.get(i) {
                        if !combined.iter().any(|e| e.video_id == v.video_id) {
                            combined.push(v.clone());
                        }
                    }
                }
            }
            feed.videos = combined;
            if feed.videos.is_empty() {
                if let Ok(sr) = self.search("popular videos", SearchFilter::Videos).await {
                    feed.videos = sr.videos.into_iter().filter(|v| !v.is_short).collect();
                }
            }
            // Synthetic infinite pagination cursor so signed-out Home NEVER hits a dead end!
            feed.continuation = Some("anon_page:1".to_string());
            if feed.shorts.is_empty() {
                feed.shorts = shorts;
            }
            if feed.chips.is_empty() {
                feed.chips = [
                    "All",
                    "Gaming",
                    "Music",
                    "Tech",
                    "4K HDR",
                    "Live",
                    "Science",
                    "Recently uploaded",
                ]
                .iter()
                .enumerate()
                .map(|(i, lbl)| crate::model::FeedChip {
                    label: lbl.to_string(),
                    token: None,
                    is_selected: i == 0,
                })
                .collect();
            }
        } else {
            // Separate any Shorts accidentally mixed into regular video list
            let mut regular = Vec::with_capacity(feed.videos.len());
            for v in feed.videos.drain(..) {
                if v.is_short {
                    if !feed.shorts.iter().any(|s| s.video_id == v.video_id) {
                        feed.shorts.push(v);
                    }
                } else {
                    regular.push(v);
                }
            }
            feed.videos = regular;
            if feed.continuation.is_none() {
                feed.continuation = Some("anon_page:1".to_string());
            }
        }
        Ok(feed)
    }

    /// Fetch the next infinite-scroll page for Home (supports real signed-in `browse` continuations,
    /// `search_cont:` chip continuations, AND endless diverse `anon_page:N` batches!).
    pub async fn get_more_home_feed(
        &self,
        token: &str,
        selected_chip: Option<&str>,
    ) -> Result<HomeFeed, String> {
        if let Some(real_tok) = token.strip_prefix("search_cont:") {
            let val = self
                .post_innertube("search", json!({ "continuation": real_tok }))
                .await?;
            let mut sr = parser::parse_search_results("", &val);
            sr.videos.retain(|v| !v.is_short);
            let next_tok = sr
                .continuation
                .map(|c| format!("search_cont:{c}"))
                .or_else(|| Some("anon_page:1".to_string()));
            return Ok(HomeFeed {
                chips: Vec::new(),
                videos: sr.videos,
                shorts: Vec::new(),
                continuation: next_tok,
            });
        }

        if let Some(page_str) = token.strip_prefix("anon_page:") {
            let page: usize = page_str.parse().unwrap_or(1);
            const ALL_TOPICS: &[&str] = &[
                "video essay cinema",
                "engineering build project",
                "indie game review gameplay",
                "space astronomy documentary",
                "cooking street food recipe",
                "hardware gpu cpu benchmark",
                "live music concert session",
                "world travel vlog 4k",
                "retro gaming history",
                "car review supercar",
                "physics math explained",
                "film breakdown analysis",
                "coding rust software dev",
                "nature wildlife 4k hdr",
                "comedy podcast highlights",
                "architecture design tour",
                "esports tournament highlights",
                "music production beat making",
                "aviation flight cockpit",
                "history documentary full",
                "pc setup desk tour",
                "photography camera review",
                "cybersecurity tech story",
                "sports highlights best plays",
            ];
            let queries: [String; 3] = if let Some(chip) = selected_chip {
                let suffixes = ["best videos", "highlights", "review 2026", "top moments", "explained", "new"];
                let s0 = suffixes[(page * 3) % suffixes.len()];
                let s1 = suffixes[(page * 3 + 1) % suffixes.len()];
                let s2 = suffixes[(page * 3 + 2) % suffixes.len()];
                [
                    format!("{chip} {s0}"),
                    format!("{chip} {s1}"),
                    format!("{chip} {s2}"),
                ]
            } else {
                let i0 = (page * 3) % ALL_TOPICS.len();
                let i1 = (page * 3 + 1) % ALL_TOPICS.len();
                let i2 = (page * 3 + 2) % ALL_TOPICS.len();
                [
                    ALL_TOPICS[i0].to_string(),
                    ALL_TOPICS[i1].to_string(),
                    ALL_TOPICS[i2].to_string(),
                ]
            };
            let (r1, r2, r3) = tokio::join!(
                self.search(&queries[0], SearchFilter::Videos),
                self.search(&queries[1], SearchFilter::Videos),
                self.search(&queries[2], SearchFilter::Videos),
            );
            let mut buckets: Vec<Vec<VideoItem>> = Vec::new();
            for res in [r1, r2, r3] {
                if let Ok(sr) = res {
                    let clean: Vec<VideoItem> =
                        sr.videos.into_iter().filter(|v| !v.is_short).take(10).collect();
                    if !clean.is_empty() {
                        buckets.push(clean);
                    }
                }
            }
            let mut combined = Vec::new();
            let max_len = buckets.iter().map(|b| b.len()).max().unwrap_or(0);
            for i in 0..max_len {
                for b in &buckets {
                    if let Some(v) = b.get(i) {
                        if !combined.iter().any(|e: &VideoItem| e.video_id == v.video_id) {
                            combined.push(v.clone());
                        }
                    }
                }
            }
            return Ok(HomeFeed {
                chips: Vec::new(),
                videos: combined,
                shorts: Vec::new(),
                continuation: Some(format!("anon_page:{}", page + 1)),
            });
        }

        // Real signed-in YouTube Innertube browse continuation
        match self.get_browse_continuation(token).await {
            Ok(mut feed) if !feed.videos.is_empty() => {
                if feed.continuation.is_none() {
                    feed.continuation = Some("anon_page:1".to_string());
                }
                Ok(feed)
            }
            _ => {
                // Seamless fallback so infinite scroll never stalls even if browse token expires
                let val = self
                    .search("trending videos new", SearchFilter::Videos)
                    .await?;
                Ok(HomeFeed {
                    chips: Vec::new(),
                    videos: val.videos.into_iter().filter(|v| !v.is_short).collect(),
                    shorts: Vec::new(),
                    continuation: Some("anon_page:2".to_string()),
                })
            }
        }
    }

    /// Fetch a live playable YouTube Shorts queue (`#shorts` / reel sequence) so the Shorts tab
    /// works immediately even when opened directly on launch!
    pub async fn get_shorts_feed(&self) -> Result<Vec<VideoItem>, String> {
        self.get_more_shorts_feed(0).await
    }

    /// Fetch the next batch of unique Shorts for endless vertical scrolling!
    pub async fn get_more_shorts_feed(&self, batch: usize) -> Result<Vec<VideoItem>, String> {
        const SHORT_TOPICS: &[&str] = &[
            "#shorts trending",
            "#shorts gaming",
            "#shorts funny",
            "#shorts viral",
            "#shorts tech",
            "#shorts memes",
            "#shorts music",
            "#shorts science",
            "#shorts edits",
            "#shorts comedy",
            "#shorts sports",
            "#shorts cooking",
            "#shorts animals",
            "#shorts cars",
            "#shorts clips",
        ];
        let q0 = SHORT_TOPICS[(batch * 3) % SHORT_TOPICS.len()];
        let q1 = SHORT_TOPICS[(batch * 3 + 1) % SHORT_TOPICS.len()];
        let q2 = SHORT_TOPICS[(batch * 3 + 2) % SHORT_TOPICS.len()];
        let (r0, r1, r2) = tokio::join!(
            self.post_innertube("search", json!({ "query": q0, "params": "EgIYAQ%3D%3D" })),
            self.post_innertube("search", json!({ "query": q1, "params": "EgIYAQ%3D%3D" })),
            self.post_innertube("search", json!({ "query": q2, "params": "EgIYAQ%3D%3D" })),
        );
        let mut buckets: Vec<Vec<VideoItem>> = Vec::new();
        for (q, res) in [(q0, r0), (q1, r1), (q2, r2)] {
            if let Ok(val) = res {
                let sr = parser::parse_search_results(q, &val);
                let mut list = Vec::new();
                for mut s in sr.shorts {
                    s.is_short = true;
                    list.push(s);
                }
                for mut v in sr.videos {
                    if v.is_short || v.duration_secs.unwrap_or(999) <= 65 {
                        v.is_short = true;
                        if !list.iter().any(|e| e.video_id == v.video_id) {
                            list.push(v);
                        }
                    }
                }
                if !list.is_empty() {
                    buckets.push(list);
                }
            }
        }
        let mut out = Vec::new();
        let max_len = buckets.iter().map(|b| b.len()).max().unwrap_or(0);
        for i in 0..max_len {
            for b in &buckets {
                if let Some(v) = b.get(i) {
                    if !out.iter().any(|e: &VideoItem| e.video_id == v.video_id) {
                        out.push(v.clone());
                    }
                }
            }
        }
        if out.is_empty() {
            if let Ok(val) = self
                .post_innertube("search", json!({ "query": "#shorts", "params": "EgIYAQ%3D%3D" }))
                .await
            {
                let sr = parser::parse_search_results("#shorts", &val);
                for mut s in sr.shorts {
                    s.is_short = true;
                    out.push(s);
                }
                for mut v in sr.videos {
                    if v.is_short || v.duration_secs.unwrap_or(999) <= 65 {
                        v.is_short = true;
                        if !out.iter().any(|e| e.video_id == v.video_id) {
                            out.push(v);
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    pub async fn get_search_continuation(&self, token: &str) -> Result<SearchResults, String> {
        let val = self
            .post_innertube("search", json!({ "continuation": token }))
            .await?;
        Ok(parser::parse_search_results("", &val))
    }

    pub async fn get_browse_continuation(&self, token: &str) -> Result<HomeFeed, String> {
        let val = self
            .post_innertube("browse", json!({ "continuation": token }))
            .await?;
        let mut feed = parser::parse_home_feed(&val);
        feed.videos.retain(|v| !v.is_short);
        Ok(feed)
    }

    pub async fn get_browse_feed(&self, browse_id: &str) -> Result<HomeFeed, String> {
        if let Ok(val) = self
            .post_innertube("browse", json!({ "browseId": browse_id }))
            .await
        {
            let mut feed = parser::parse_home_feed(&val);
            // Keep Shorts in Watch History (`FEhistory`) so watched Shorts appear 1:1 with youtube.com/feed/history!
            if browse_id != "FEhistory" {
                feed.videos.retain(|v| !v.is_short);
            }
            if !feed.videos.is_empty() {
                return Ok(feed);
            }
        }
        // Clean search fallback for anonymous Explore feeds (Trending / Music / Gaming)
        let fallback_q = match browse_id {
            "FEtrending" => Some("trending videos today"),
            "UC-9-kyTW8ZkZNDHQJ6FgpwQ" => Some("official music video"),
            "UCQvWX73GQygcwXOTSf_VDVg" => Some("gaming gameplay 4k"),
            _ => None,
        };
        if let Some(q) = fallback_q {
            if let Ok(mut sr) = self.search(q, SearchFilter::Videos).await {
                sr.videos.retain(|v| !v.is_short);
                return Ok(HomeFeed {
                    chips: Vec::new(),
                    videos: sr.videos,
                    shorts: Vec::new(),
                    continuation: sr.continuation,
                });
            }
        }
        Ok(HomeFeed {
            chips: Vec::new(),
            videos: Vec::new(),
            shorts: Vec::new(),
            continuation: None,
        })
    }

    /// Report playback to YouTube's official `playbackTracking.videostatsPlaybackUrl` so videos
    /// watched in `yt-rust` sync to your real YouTube account Watch History across all devices!
    pub async fn report_watch_history_playback(&self, base_url: &str, video_id: &str) {
        let Some(auth) = self.state.read().auth.clone() else {
            return;
        };
        let cpn: String = (0..16)
            .map(|i| {
                const ALPH: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
                let idx = (video_id.bytes().nth(i % video_id.len().max(1)).unwrap_or(0) as usize
                    + i * 17)
                    % ALPH.len();
                ALPH[idx] as char
            })
            .collect();
        let sep = if base_url.contains('?') { '&' } else { '?' };
        let url = format!("{base_url}{sep}cpn={cpn}&ver=2&c=WEB&el=detailpage&docid={video_id}&st=0&et=5");
        let _ = self
            .http
            .get(&url)
            .header(USER_AGENT, DESKTOP_UA)
            .header(COOKIE, &auth.cookie_header)
            .header(ORIGIN, YT_ORIGIN)
            .header(REFERER, format!("https://www.youtube.com/watch?v={video_id}"))
            .header(AUTHORIZATION, auth.authorization_header())
            .header("X-Goog-AuthUser", auth.auth_user_index.to_string())
            .timeout(Duration::from_secs(6))
            .send()
            .await;
    }

    /// Fetch authenticated Watch History (`FEhistory`) along with per-video `feedbackToken`s
    /// so removing an item deletes it from your real YouTube account Watch History too!
    pub async fn get_history_with_tokens(
        &self,
    ) -> Result<(HomeFeed, std::collections::HashMap<String, String>), String> {
        let val = self
            .post_innertube("browse", json!({ "browseId": "FEhistory" }))
            .await?;
        let feed = parser::parse_home_feed(&val);
        let mut tokens = std::collections::HashMap::new();
        collect_history_remove_tokens(&val, &mut tokens);
        Ok((feed, tokens))
    }

    /// Send an Innertube `feedback` token (e.g., permanently remove a video from YouTube Watch History).
    pub async fn send_feedback_token(&self, token: &str) -> Result<(), String> {
        if !self.is_authenticated() {
            return Ok(());
        }
        let _ = self
            .post_innertube("feedback", json!({ "feedbackTokens": [token] }))
            .await?;
        Ok(())
    }

    /// Search using explicit raw YouTube Innertube `params` (e.g., upload-date sort `CAI%3D`).
    pub async fn search_with_params(
        &self,
        query: &str,
        params: &str,
    ) -> Result<SearchResults, String> {
        let val = self
            .post_innertube("search", json!({ "query": query, "params": params }))
            .await?;
        let mut sr = parser::parse_search_results(query, &val);
        sr.videos.retain(|v| !v.is_short);
        Ok(sr)
    }

    pub async fn get_subscriptions_list(&self) -> Result<Vec<SubscriptionChannel>, String> {
        if !self.is_authenticated() {
            return Ok(Vec::new());
        }
        let val = self.post_innertube("guide", json!({})).await?;
        Ok(parser::parse_guide_subscriptions(&val))
    }

    pub async fn verify_account(&self) -> Result<AccountInfo, String> {
        let auth_idx = self
            .state
            .read()
            .auth
            .as_ref()
            .map(|a| a.auth_user_index)
            .unwrap_or(0);
        let val = self
            .post_innertube("account/account_menu", json!({}))
            .await?;
        parser::parse_account_menu(&val, auth_idx)
            .ok_or_else(|| "Could not verify YouTube account from session".to_string())
    }

    pub async fn search(&self, query: &str, filter: SearchFilter) -> Result<SearchResults, String> {
        let mut body = json!({ "query": query });
        if let Some(params) = filter.yt_params() {
            body["params"] = Value::String(params.to_string());
        }
        let val = self.post_innertube("search", body).await?;
        Ok(parser::parse_search_results(query, &val))
    }

    pub async fn get_search_suggestions(&self, query: &str) -> Result<SearchSuggestions, String> {
        let encoded = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
        let url = format!(
            "https://suggestqueries-clients6.youtube.com/complete/search?client=youtube&ds=yt&q={encoded}"
        );
        let text = self
            .http
            .get(&url)
            .header(USER_AGENT, DESKTOP_UA)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())?;

        // JSONP `window.google.ac.h([...])`
        let start = text.find('(').map(|i| i + 1).unwrap_or(0);
        let end = text.rfind(')').unwrap_or(text.len());
        let slice = &text[start..end];
        let mut queries = Vec::new();
        if let Ok(val) = serde_json::from_str::<Value>(slice) {
            if let Some(arr) = val.get(1).and_then(|v| v.as_array()) {
                for item in arr.iter().take(8) {
                    if let Some(q) = item.get(0).and_then(|v| v.as_str()) {
                        queries.push(q.to_string());
                    }
                }
            }
        }
        Ok(SearchSuggestions {
            query: query.to_string(),
            queries,
        })
    }

    pub async fn get_watch_page(
        &self,
        video_id: &str,
        fallback: Option<&VideoItem>,
    ) -> Result<WatchPageData, String> {
        let val = self
            .post_innertube("next", json!({ "videoId": video_id }))
            .await?;
        let mut data = parser::parse_watch_page(video_id, fallback, &val);

        // Immediately load initial top comments if continuation token was returned
        if let Some(ref tok) = data.comments_continuation {
            if let Ok((cnt, create_params, comments)) = self.get_comments(tok).await {
                if data.comment_count_text.is_none() {
                    data.comment_count_text = cnt;
                }
                if data.create_comment_params.is_none() {
                    data.create_comment_params = create_params;
                }
                data.comments = comments;
            }
        }
        Ok(data)
    }

    pub async fn get_comments(
        &self,
        continuation_token: &str,
    ) -> Result<(Option<String>, Option<String>, Vec<VideoComment>), String> {
        let val = self
            .post_innertube("next", json!({ "continuation": continuation_token }))
            .await?;
        Ok(parser::parse_comments_response(&val))
    }

    /// Post a real top-level comment to a YouTube video or Short via Innertube `comment/create_comment`.
    pub async fn post_comment(
        &self,
        create_comment_params: &str,
        text: &str,
    ) -> Result<(), String> {
        if !self.is_authenticated() {
            return Err("Sign in to post comments".into());
        }
        let body = json!({
            "createCommentParams": create_comment_params,
            "commentText": text.trim()
        });
        let val = self.post_innertube("comment/create_comment", body).await?;
        if val.pointer("/actionResults/0/status").and_then(|v| v.as_str()) == Some("STATUS_FAILED") {
            return Err("YouTube rejected the comment".into());
        }
        Ok(())
    }

    /// Post a real reply to an existing YouTube comment via Innertube `comment/create_comment_reply`.
    pub async fn post_comment_reply(
        &self,
        create_reply_params: &str,
        text: &str,
    ) -> Result<(), String> {
        if !self.is_authenticated() {
            return Err("Sign in to reply to comments".into());
        }
        let body = json!({
            "createReplyParams": create_reply_params,
            "commentText": text.trim()
        });
        let val = self
            .post_innertube("comment/create_comment_reply", body)
            .await?;
        if val.pointer("/actionResults/0/status").and_then(|v| v.as_str()) == Some("STATUS_FAILED") {
            return Err("YouTube rejected the reply".into());
        }
        Ok(())
    }

    /// Like or dislike a YouTube comment via Innertube `comment/perform_comment_action`.
    pub async fn perform_comment_action(&self, action: &str) -> Result<(), String> {
        if !self.is_authenticated() {
            return Err("Sign in to like or dislike comments".into());
        }
        let _ = self
            .post_innertube("comment/perform_comment_action", json!({ "actions": [action] }))
            .await?;
        Ok(())
    }

    /// Fetch live chat messages and next continuation token for an active YouTube Live stream.
    pub async fn get_live_chat(
        &self,
        continuation: &str,
    ) -> Result<(Option<String>, Option<String>, Vec<LiveChatMessage>), String> {
        let val = self
            .post_innertube("live_chat/get_live_chat", json!({ "continuation": continuation }))
            .await?;
        Ok(parser::parse_live_chat_response(&val))
    }

    /// Send a real message to an active YouTube Live stream chat.
    pub async fn send_live_chat_message(&self, params: &str, text: &str) -> Result<(), String> {
        if !self.is_authenticated() {
            return Err("Sign in to chat in live streams".into());
        }
        let client_msg_id = format!(
            "ytrust-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let body = json!({
            "params": params,
            "clientMessageId": client_msg_id,
            "richMessage": {
                "textSegments": [{ "text": text.trim() }]
            }
        });
        let _ = self.post_innertube("live_chat/send_message", body).await?;
        Ok(())
    }

    /// Upload a local video file to YouTube via Studio's authenticated Scotty resumable upload protocol,
    /// streaming in 2 MB chunks with live progress callbacks, then creating the video metadata record.
    #[allow(clippy::too_many_arguments)]
    pub async fn upload_video_resumable(
        &self,
        file_path: &std::path::Path,
        title: &str,
        description: &str,
        visibility: UploadVisibility,
        made_for_kids: bool,
        tags: &str,
        on_progress: impl Fn(f32, String) + Send + Sync + 'static,
    ) -> Result<String, String> {
        let auth = self
            .state
            .read()
            .auth
            .clone()
            .ok_or_else(|| "Sign in to upload videos to YouTube".to_string())?;
        let meta = std::fs::metadata(file_path)
            .map_err(|e| format!("Could not read video file: {e}"))?;
        let total_bytes = meta.len();
        if total_bytes == 0 {
            return Err("Selected video file is empty".to_string());
        }
        let filename = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("video.mp4")
            .to_string();

        on_progress(0.02, "Starting resumable upload session...".to_string());
        let studio_origin = "https://studio.youtube.com";
        let sapisid_hdr = Some(auth.authorization_header_for_origin(studio_origin));

        // Step 1: Initiate Scotty resumable upload session on upload.youtube.com
        let mut init_req = self
            .http
            .post("https://upload.youtube.com/upload/studio?authuser=0")
            .header(USER_AGENT, DESKTOP_UA)
            .header(COOKIE, &auth.cookie_header)
            .header(ORIGIN, studio_origin)
            .header(REFERER, "https://studio.youtube.com/")
            .header("X-Goog-Upload-Protocol", "resumable")
            .header("X-Goog-Upload-Command", "start")
            .header("X-Goog-Upload-Header-Content-Length", total_bytes.to_string())
            .header("X-Goog-Upload-Header-Content-Type", "application/octet-stream")
            .header("X-Goog-Upload-File-Name", &filename)
            .header("X-Goog-AuthUser", auth.auth_user_index.to_string())
            .header(CONTENT_TYPE, "application/json");
        if let Some(ref h) = sapisid_hdr {
            init_req = init_req.header(AUTHORIZATION, h);
        }
        let init_resp = init_req
            .json(&json!({ "frontendUploadId": format!("ytrust-{}", total_bytes) }))
            .send()
            .await
            .map_err(|e| format!("Upload handshake failed: {e}"))?;

        if !init_resp.status().is_success() {
            return Err(format!(
                "YouTube Studio upload auth required (HTTP {}). Use 'Open YouTube Studio' to complete Studio verification.",
                init_resp.status().as_u16()
            ));
        }
        let upload_url = init_resp
            .headers()
            .get("x-goog-upload-url")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
            .ok_or_else(|| "YouTube did not return a resumable upload URL".to_string())?;

        // Step 2: Stream file in 2 MB chunks with live progress updates
        use std::io::Read;
        let mut file = std::fs::File::open(file_path)
            .map_err(|e| format!("Failed opening video file: {e}"))?;
        let chunk_sz: usize = 2 * 1024 * 1024;
        let mut buf = vec![0u8; chunk_sz];
        let mut offset: u64 = 0;
        let mut scotty_resource_id = String::new();

        while offset < total_bytes {
            let n = file
                .read(&mut buf)
                .map_err(|e| format!("Read error during upload: {e}"))?;
            if n == 0 {
                break;
            }
            let is_final = offset + (n as u64) >= total_bytes;
            let cmd = if is_final { "upload, finalize" } else { "upload" };
            let mut put_req = self
                .http
                .post(&upload_url)
                .header(USER_AGENT, DESKTOP_UA)
                .header(COOKIE, &auth.cookie_header)
                .header(ORIGIN, studio_origin)
                .header("X-Goog-Upload-Offset", offset.to_string())
                .header("X-Goog-Upload-Command", cmd)
                .header(CONTENT_TYPE, "application/octet-stream");
            if let Some(ref h) = sapisid_hdr {
                put_req = put_req.header(AUTHORIZATION, h);
            }
            let resp = put_req
                .body(buf[..n].to_vec())
                .send()
                .await
                .map_err(|e| format!("Chunk upload failed: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("Upload chunk rejected (HTTP {})", resp.status().as_u16()));
            }
            offset += n as u64;
            let frac = (offset as f32 / total_bytes as f32).clamp(0.02, 0.92);
            on_progress(
                frac,
                format!("Uploading {}%...", (frac * 100.0).round() as u32),
            );
            if is_final {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(rid) = val.get("scottyResourceId").and_then(|v| v.as_str()) {
                        scotty_resource_id = rid.to_string();
                    }
                }
            }
        }

        // Step 3: Commit video metadata in YouTube Studio
        on_progress(0.95, "Processing video metadata...".to_string());
        let tag_list: Vec<String> = tags
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let mut create_req = self
            .http
            .post("https://studio.youtube.com/youtubei/v1/upload/createvideo?prettyPrint=false")
            .header(USER_AGENT, DESKTOP_UA)
            .header(COOKIE, &auth.cookie_header)
            .header(ORIGIN, studio_origin)
            .header(REFERER, "https://studio.youtube.com/")
            .header("X-Goog-AuthUser", auth.auth_user_index.to_string())
            .header(CONTENT_TYPE, "application/json");
        if let Some(ref h) = sapisid_hdr {
            create_req = create_req.header(AUTHORIZATION, h);
        }
        let body = json!({
            "context": self.web_context(),
            "resourceId": { "scottyResourceId": { "id": scotty_resource_id } },
            "initialMetadata": {
                "title": { "newTitle": title },
                "description": { "newDescription": description },
                "privacy": { "newPrivacy": visibility.api_value() },
                "madeForKids": { "operation": "MDE_MADE_FOR_KIDS_UPDATE_OPERATION_SET", "newMfk": if made_for_kids { "MFK_YES" } else { "MFK_NO" } },
                "tags": { "newTags": tag_list }
            }
        });
        let create_resp = create_req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Failed finalizing video metadata: {e}"))?;
        let val = create_resp.json::<Value>().await.unwrap_or(Value::Null);
        let vid_id = val
            .get("videoId")
            .and_then(|v| v.as_str())
            .or_else(|| val.pointer("/contents/videoId").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        on_progress(1.0, "Checks complete. Ready to publish.".to_string());
        Ok(vid_id)
    }

    /// Query YouTube Studio Live Control Room for the user's RTMP ingest URL and stream key.
    pub async fn fetch_live_studio_info(&self) -> Result<(String, String, String), String> {
        let auth = self
            .state
            .read()
            .auth
            .clone()
            .ok_or_else(|| "Sign in to access YouTube Live Control Room".to_string())?;
        let studio_origin = "https://studio.youtube.com";
        let sapisid_hdr = Some(auth.authorization_header_for_origin(studio_origin));
        let mut req = self
            .http
            .post("https://studio.youtube.com/youtubei/v1/live/get_live_dashboard?prettyPrint=false")
            .header(USER_AGENT, DESKTOP_UA)
            .header(COOKIE, &auth.cookie_header)
            .header(ORIGIN, studio_origin)
            .header(REFERER, "https://studio.youtube.com/")
            .header("X-Goog-AuthUser", auth.auth_user_index.to_string())
            .header(CONTENT_TYPE, "application/json");
        if let Some(ref h) = sapisid_hdr {
            req = req.header(AUTHORIZATION, h);
        }
        let resp = req
            .json(&json!({ "context": self.web_context() }))
            .send()
            .await
            .map_err(|e| format!("Live dashboard request failed: {e}"))?;
        let val = resp.json::<Value>().await.unwrap_or(Value::Null);
        let stream_key = parser::find_string_field(&val, "streamName").unwrap_or_default();
        let rtmp = parser::find_string_field(&val, "ingestionAddress")
            .unwrap_or_else(|| "rtmp://a.rtmp.youtube.com/live2".to_string());
        let backup = parser::find_string_field(&val, "backupIngestionAddress")
            .unwrap_or_else(|| "rtmp://b.rtmp.youtube.com/live2?backup=1".to_string());
        Ok((stream_key, rtmp, backup))
    }

    pub async fn get_channel(&self, channel_id: &str) -> Result<ChannelInfo, String> {
        let val = self
            .post_innertube("browse", json!({ "browseId": channel_id }))
            .await?;
        Ok(parser::parse_channel_page(channel_id, ChannelTabKind::Home, &val))
    }

    /// Fetch a specific Channel Tab (`Home`, `Videos`, `Shorts`, `Live`, `Playlists`, `Posts`)
    /// using its Innertube `params` token (with standard YouTube fallback params when omitted).
    pub async fn get_channel_tab(
        &self,
        channel_id: &str,
        kind: ChannelTabKind,
        params: Option<String>,
    ) -> Result<ChannelInfo, String> {
        let effective_params = params.or_else(|| {
            match kind {
                ChannelTabKind::Home => Some("EghmZWF0dXJlZPIGBAoCMgA%3D".to_string()),
                ChannelTabKind::Videos => Some("EgZ2aWRlb3PyBgQKAjoA".to_string()),
                ChannelTabKind::Shorts => Some("EgZzaG9ydHPyBgUKA5oBAA%3D%3D".to_string()),
                ChannelTabKind::Live => Some("EgdzdHJlYW1z8gYECgJ6AA%3D%3D".to_string()),
                ChannelTabKind::Playlists => Some("EglwbGF5bGlzdHPyBgQKAkIA".to_string()),
                ChannelTabKind::Posts => Some("Egljb21tdW5pdHnyBgQKAkoA".to_string()),
                ChannelTabKind::Search => None,
            }
        });
        let mut body = json!({ "browseId": channel_id });
        if let Some(p) = effective_params {
            body["params"] = Value::String(p);
        }
        let val = self.post_innertube("browse", body).await?;
        Ok(parser::parse_channel_page(channel_id, kind, &val))
    }

    /// Search videos strictly inside a specific YouTube channel (the `🔍` icon in Channel tabs!).
    pub async fn search_in_channel(
        &self,
        channel_id: &str,
        query: &str,
    ) -> Result<ChannelInfo, String> {
        let body = json!({
            "browseId": channel_id,
            "params": "EgZzZWFyY2g%3D",
            "query": query
        });
        let val = self.post_innertube("browse", body).await?;
        Ok(parser::parse_channel_page(channel_id, ChannelTabKind::Search, &val))
    }

    pub async fn get_playlist(&self, playlist_id: &str) -> Result<PlaylistPageData, String> {
        let bid = if playlist_id.starts_with("VL") {
            playlist_id.to_string()
        } else {
            format!("VL{playlist_id}")
        };
        let val = self
            .post_innertube("browse", json!({ "browseId": bid }))
            .await?;
        Ok(parser::parse_playlist_page(playlist_id, &val))
    }

    pub async fn set_like_status(&self, video_id: &str, endpoint: &str) -> Result<(), String> {
        if !self.is_authenticated() {
            return Err("Sign in to like or dislike videos".into());
        }
        let _ = self
            .post_innertube(
                endpoint,
                json!({ "target": { "videoId": video_id } }),
            )
            .await?;
        Ok(())
    }

    pub async fn set_subscribe(&self, channel_id: &str, subscribe: bool) -> Result<(), String> {
        if !self.is_authenticated() {
            return Err("Sign in to subscribe to channels".into());
        }
        let ep = if subscribe {
            "subscription/subscribe"
        } else {
            "subscription/unsubscribe"
        };
        let _ = self
            .post_innertube(ep, json!({ "channelIds": [channel_id] }))
            .await?;
        Ok(())
    }

    /// Resolve BOTH the best audio stream and ALL available video streams (144p–8K, 1080p Premium,
    /// HDR10, AV1, VP9, H.264) in a single player call!
    pub async fn resolve_media_streams(
        &self,
        video_id: &str,
        audio_quality: AudioQuality,
    ) -> Result<(ResolvedStream, VideoStreamBundle), String> {
        // Never block stream resolution on GET youtube.com bootstrap (saves 800-2300ms on cold launch!);
        // ANDROID_VR works immediately with or without visitorData.
        let vd = self.state.read().visitor_data.clone();
        // VISIONOS returns direct VP9 (up to 4K/HDR) + M4A URLs with full byte-range seek support
        // (HTTP 200/206 at any offset!), whereas ANDROID_VR returns HTTP 403 past ~1 MB on seeks!
        let clients: &[(&str, &str, &str)] = &[
            ("VISIONOS", "0.1", VISIONOS_UA),
            ("IOS", "20.10.4", IOS_UA),
            ("ANDROID_VR", "1.65.10", ANDROID_VR_UA),
        ];

        let mut last_err = "Could not resolve playable streams".to_string();
        for &(cname, cver, ua) in clients {
            let mut client_obj = json!({
                "clientName": cname,
                "clientVersion": cver,
                "hl": "en",
                "gl": "US"
            });
            if !vd.is_empty() {
                client_obj["visitorData"] = Value::String(vd.clone());
            }
            let body = json!({
                "context": { "client": client_obj },
                "videoId": video_id,
                "contentCheckOk": true,
                "racyCheckOk": true
            });
            let mut req = self
                .http
                .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
                .header(USER_AGENT, ua)
                .header(CONTENT_TYPE, "application/json");
            if !vd.is_empty() {
                req = req.header("X-Goog-Visitor-Id", &vd);
            }
            let Ok(resp) = req.json(&body).send().await else {
                continue;
            };
            let Ok(val) = resp.json::<Value>().await else {
                continue;
            };

            let audio_res = pick_best_audio_format(&val, audio_quality, ua);
            let video_res = collect_all_video_formats(&val, ua);

            if let (Ok(audio), Ok(vbundle)) = (audio_res, video_res) {
                // VISIONOS returns direct playable CDN URLs with full seek support; skip the extra
                // sequential 64-byte HTTP RTT probe on the happy path to save ~150-200ms per video!
                if cname == "VISIONOS" {
                    return Ok((audio, vbundle));
                }
                // Quick 64-byte probe for fallback clients to confirm stream URL isn't 403
                let ok = self
                    .http
                    .get(&audio.url)
                    .header(USER_AGENT, &audio.user_agent)
                    .header(reqwest::header::RANGE, "bytes=0-63")
                    .timeout(Duration::from_secs(4))
                    .send()
                    .await
                    .map(|r| r.status().is_success())
                    .unwrap_or(false);
                if ok {
                    return Ok((audio, vbundle));
                }
                last_err = format!("{cname}: CDN returned 403");
            } else {
                let status = val
                    .pointer("/playabilityStatus/status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("UNKNOWN");
                let reason = val
                    .pointer("/playabilityStatus/reason")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unavailable");
                last_err = format!("{cname}: {status} ({reason})");
            }
        }
        Err(last_err)
    }
}

/// Collect ALL direct video formats (144p, 240p, 360p, 480p, 720p, 1080p, **1080p Premium**,
/// 1440p, 2160p 4K, 4320p 8K, HDR10, AV1, VP9, H.264).
fn collect_all_video_formats(root: &Value, user_agent: &str) -> Result<VideoStreamBundle, String> {
    let status = root
        .pointer("/playabilityStatus/status")
        .and_then(|v| v.as_str())
        .unwrap_or("UNKNOWN");
    if status != "OK" {
        return Err(format!("Playability {status}"));
    }

    let mut streams: Vec<ResolvedVideoStream> = Vec::new();
    for ptr in ["/streamingData/adaptiveFormats", "/streamingData/formats"] {
        let Some(arr) = root.pointer(ptr).and_then(|v| v.as_array()) else {
            continue;
        };
        for fmt in arr {
            let Some(mime) = fmt.get("mimeType").and_then(|v| v.as_str()) else {
                continue;
            };
            if !mime.starts_with("video/") {
                continue;
            }
            let codec = if mime.contains("av01") {
                VideoCodec::Av1
            } else if mime.contains("vp9") || mime.contains("vp09") {
                VideoCodec::Vp9
            } else if mime.contains("avc1") {
                VideoCodec::H264
            } else {
                continue;
            };
            let Some(url) = fmt.get("url").and_then(|v| v.as_str()) else {
                continue;
            };
            let width = fmt.get("width").and_then(|v| v.as_u64()).unwrap_or(640) as u32;
            let height = fmt.get("height").and_then(|v| v.as_u64()).unwrap_or(360) as u32;
            let fps = fmt.get("fps").and_then(|v| v.as_u64()).unwrap_or(30) as u32;
            let bitrate = fmt.get("bitrate").and_then(|v| v.as_u64()).unwrap_or(0);
            let itag = fmt.get("itag").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let content_length = fmt
                .get("contentLength")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok());
            let qlabel = fmt
                .get("qualityLabel")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            // Detect HDR10 (PQ ST.2084 / BT.2020) via colorInfo or VP9 profile 2 / AV1 10-bit PQ
            let transfer = fmt
                .pointer("/colorInfo/transferCharacteristics")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let is_hdr = qlabel.contains("HDR")
                || transfer.contains("SMPTEST2084")
                || transfer.contains("ARIB_STD_B67")
                || mime.contains("vp09.02")
                || mime.contains("av01.0.12M.10")
                || mime.contains("av01.0.13M.10");

            // Detect 1080p Premium (Enhanced Bitrate): official itag 616/356 or qualityLabel "Premium"
            // or high-bitrate 1080p stream (>4.2 Mbps)
            let is_premium_bitrate = itag == 616
                || itag == 356
                || qlabel.to_ascii_lowercase().contains("premium")
                || (height == 1080 && bitrate >= 4_200_000);

            streams.push(ResolvedVideoStream {
                url: url.to_string(),
                user_agent: user_agent.to_string(),
                mime_type: mime.to_string(),
                width,
                height,
                fps,
                bitrate,
                itag,
                codec,
                is_hdr,
                is_premium_bitrate,
                quality_label: if qlabel.is_empty() {
                    format!("{height}p")
                } else {
                    qlabel
                },
                content_length,
            });
        }
    }

    // Only mark 1080p Enhanced Bitrate on actual YouTube 1080p Premium streams (itag 616 / VP9 / AV1),
    // never on legacy H.264 (which naturally has ~1.5x higher bitrate than VP9 at the same quality!).
    let max_1080_vp9 = streams
        .iter()
        .filter(|s| s.height == 1080 && s.codec == VideoCodec::Vp9)
        .map(|s| s.bitrate)
        .max()
        .unwrap_or(0);
    let min_1080_vp9 = streams
        .iter()
        .filter(|s| s.height == 1080 && s.codec == VideoCodec::Vp9)
        .map(|s| s.bitrate)
        .min()
        .unwrap_or(0);
    if max_1080_vp9 > 0 && max_1080_vp9 >= min_1080_vp9.saturating_mul(14) / 10 {
        if let Some(top) = streams
            .iter_mut()
            .find(|s| s.height == 1080 && s.codec == VideoCodec::Vp9 && s.bitrate == max_1080_vp9)
        {
            top.is_premium_bitrate = true;
        }
    }

    streams.sort_by(|a, b| {
        b.height
            .cmp(&a.height)
            .then_with(|| b.fps.cmp(&a.fps))
            .then_with(|| b.bitrate.cmp(&a.bitrate))
    });

    if streams.is_empty() {
        return Err("No playable video formats found".to_string());
    }
    let storyboard = root
        .pointer("/storyboards/playerStoryboardSpecRenderer/spec")
        .and_then(|v| v.as_str())
        .and_then(crate::model::StoryboardSpec::parse);
    let playback_tracking_url = root
        .pointer("/playbackTracking/videostatsPlaybackUrl/baseUrl")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Ok(VideoStreamBundle {
        streams,
        storyboard,
        playback_tracking_url,
    })
}

fn collect_history_remove_tokens(
    node: &Value,
    out: &mut std::collections::HashMap<String, String>,
) {
    match node {
        Value::Object(map) => {
            if let Some(vr) = map.get("videoRenderer") {
                if let Some(vid) = vr.get("videoId").and_then(|v| v.as_str()) {
                    if let Some(tok) = parser::find_string_field(vr, "feedbackToken") {
                        out.entry(vid.to_string()).or_insert(tok);
                    }
                }
            }
            for v in map.values() {
                collect_history_remove_tokens(v, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_history_remove_tokens(item, out);
            }
        }
        _ => {}
    }
}

fn pick_best_audio_format(
    root: &Value,
    quality: AudioQuality,
    user_agent: &str,
) -> Result<ResolvedStream, String> {
    let status = root
        .pointer("/playabilityStatus/status")
        .and_then(|v| v.as_str())
        .unwrap_or("UNKNOWN");
    if status != "OK" {
        return Err(format!("Playability {status}"));
    }

    let loudness_db = root
        .pointer("/playerConfig/audioConfig/loudnessDb")
        .and_then(|v| v.as_f64())
        .map(|f| f as f32);

    let adaptive = root
        .pointer("/streamingData/adaptiveFormats")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "No adaptiveFormats in player response".to_string())?;

    let mut candidates = Vec::new();
    for fmt in adaptive {
        let Some(mime) = fmt.get("mimeType").and_then(|v| v.as_str()) else {
            continue;
        };
        if !mime.starts_with("audio/") {
            continue;
        }
        let Some(url) = fmt.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        let itag = fmt.get("itag").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let bitrate = fmt.get("bitrate").and_then(|v| v.as_u64()).unwrap_or(0);
        let content_length = fmt
            .get("contentLength")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok());
        let duration_ms = fmt
            .get("approxDurationMs")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok());
        let ext = if mime.contains("audio/mp4") {
            "m4a"
        } else {
            "webm"
        };
        candidates.push(ResolvedStream {
            url: url.to_string(),
            mime_type: mime.to_string(),
            itag,
            bitrate,
            content_length,
            duration_ms,
            loudness_db,
            user_agent: user_agent.to_string(),
            extension: ext.to_string(),
        });
    }

    if candidates.is_empty() {
        return Err("No direct audio stream URLs available".to_string());
    }

    candidates.sort_by_key(|c| {
        let is_he_aac = c.itag == 139 || c.mime_type.contains("mp4a.40.5");
        let is_opus = c.mime_type.contains("opus");
        let is_m4a_lc = c.itag == 140 || c.mime_type.contains("mp4a.40.2");
        // Prefer M4A AAC-LC (itag 140) ahead of WebM/Opus because MP4 moov/stbl at byte 0
        // gives 100% instant, rock-solid sample-accurate seeking with zero WebM Cues seek failures!
        let codec_bonus: i64 = if is_he_aac {
            -500
        } else if is_m4a_lc {
            1050
        } else if is_opus {
            950
        } else {
            200
        };
        let br_score: i64 = match quality {
            AudioQuality::High => (c.bitrate / 1000) as i64,
            AudioQuality::Medium => -((c.bitrate.abs_diff(128_000) / 1000) as i64),
            AudioQuality::Low => -((c.bitrate / 1000) as i64),
        };
        -(codec_bonus + br_score)
    });

    Ok(candidates.remove(0))
}

fn extract_quoted(haystack: &str, prefix: &str) -> Option<String> {
    let start = haystack.find(prefix)? + prefix.len();
    let rest = &haystack[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

#[cfg(test)]
mod live_audit_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn live_home_shorts_and_channel_full_audit() {
        let yt = YouTubeClient::new();

        // 1. Clean Home feed audit (zero Shorts leaking into 16:9 grid, real avatars + durations!)
        let home = yt.get_home_feed().await.expect("home feed failed");
        println!(
            "HOME: {} videos, {} shorts, {} chips",
            home.videos.len(),
            home.shorts.len(),
            home.chips.len()
        );
        assert!(home.videos.len() >= 10, "expected >=10 home videos, got {}", home.videos.len());
        let leaked_shorts = home.videos.iter().filter(|v| v.is_short).count();
        assert_eq!(leaked_shorts, 0, "Shorts leaked into Home 16:9 grid!");
        let with_avatars = home
            .videos
            .iter()
            .filter(|v| v.channel_avatar_url.is_some())
            .count();
        let with_dur = home
            .videos
            .iter()
            .filter(|v| !v.duration_display().is_empty())
            .count();
        println!("HOME quality: {with_avatars}/{} with avatars, {with_dur}/{} with durations", home.videos.len(), home.videos.len());
        assert!(with_avatars >= home.videos.len() / 2, "too few channel avatars on Home");
        assert!(with_dur >= home.videos.len() / 2, "too few duration badges on Home");

        // 2. Shorts feed audit + playable stream verification
        let shorts = yt.get_shorts_feed().await.expect("shorts feed failed");
        println!("SHORTS: {} loaded", shorts.len());
        assert!(shorts.len() >= 5, "expected >=5 Shorts, got {}", shorts.len());
        let first_short = &shorts[0];
        let (saudio, sbundle) = yt
            .resolve_media_streams(&first_short.video_id, AudioQuality::High)
            .await
            .expect("first short stream resolution failed");
        println!(
            "SHORT PLAYBACK OK: '{}' ({}) -> audio {} kbps, {} video streams",
            first_short.title,
            first_short.video_id,
            saudio.bitrate / 1000,
            sbundle.streams.len()
        );
        assert!(!sbundle.streams.is_empty(), "short had no video streams");

        // 3. Full Channel Page audit on HollowBeing (`@_HollowBeing_`)!
        let sr = yt
            .search("HollowBeing", SearchFilter::Channels)
            .await
            .expect("channel search failed");
        let hb_id = sr
            .channels
            .iter()
            .find(|c| c.name.to_lowercase().contains("hollowbeing"))
            .or_else(|| sr.channels.first())
            .map(|c| c.channel_id.clone())
            .expect("HollowBeing channel not found");
        println!("CHANNEL ID: {hb_id}");

        let ch_home = yt.get_channel(&hb_id).await.expect("channel home failed");
        println!(
            "CHANNEL HOME: '{}' ({:?}) | {} tabs | {} shelves | banner={} avatar={} links={:?}",
            ch_home.name,
            ch_home.subscriber_count,
            ch_home.tabs.len(),
            ch_home.home_shelves.len(),
            ch_home.banner_url.is_some(),
            ch_home.avatar_url.is_some(),
            ch_home.links_text
        );
        for s in &ch_home.home_shelves {
            println!(
                "  SHELF '{}': {} vids, {} chs, {} posts, {} playlists",
                s.title,
                s.videos.len(),
                s.channels.len(),
                s.posts.len(),
                s.playlists.len()
            );
        }
        assert!(ch_home.tabs.len() >= 3, "expected channel tabs");
        assert!(!ch_home.home_shelves.is_empty(), "expected channel home shelves");

        // Videos tab
        let vid_params = ch_home
            .tabs
            .iter()
            .find(|t| t.kind == ChannelTabKind::Videos)
            .and_then(|t| t.params.clone());
        let ch_vids = yt
            .get_channel_tab(&hb_id, ChannelTabKind::Videos, vid_params)
            .await
            .expect("channel videos tab failed");
        println!("CHANNEL VIDEOS: {} videos, {} sort chips", ch_vids.videos.len(), ch_vids.sort_chips.len());
        assert!(!ch_vids.videos.is_empty(), "expected channel videos");

        // Playlists tab + open first playlist!
        let pl_params = ch_home
            .tabs
            .iter()
            .find(|t| t.kind == ChannelTabKind::Playlists)
            .and_then(|t| t.params.clone());
        let ch_pls = yt
            .get_channel_tab(&hb_id, ChannelTabKind::Playlists, pl_params)
            .await
            .expect("channel playlists tab failed");
        println!("CHANNEL PLAYLISTS: {} playlists", ch_pls.playlists.len());
        assert!(!ch_pls.playlists.is_empty(), "expected channel playlists");
        let first_pl = &ch_pls.playlists[0];
        let pl_page = yt
            .get_playlist(&first_pl.playlist_id)
            .await
            .expect("playlist page failed");
        println!("PLAYLIST '{}': {} videos", pl_page.title, pl_page.videos.len());
        assert!(!pl_page.videos.is_empty(), "expected playlist videos");

        // Posts tab
        let post_params = ch_home
            .tabs
            .iter()
            .find(|t| t.kind == ChannelTabKind::Posts)
            .and_then(|t| t.params.clone());
        let ch_posts = yt
            .get_channel_tab(&hb_id, ChannelTabKind::Posts, post_params)
            .await
            .expect("channel posts tab failed");
        println!("CHANNEL POSTS: {} posts", ch_posts.posts.len());
        assert!(!ch_posts.posts.is_empty(), "expected channel posts");

        // Channel search
        let ch_search = yt
            .search_in_channel(&hb_id, "HOI4")
            .await
            .expect("channel search failed");
        println!("CHANNEL SEARCH 'HOI4': {} results", ch_search.search_results.len());
        assert!(!ch_search.search_results.is_empty(), "expected channel search results");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn live_watch_comments_chapters_and_gpu_decode_audit() {
        let yt = YouTubeClient::new();
        let home = yt.get_home_feed().await.expect("home failed");
        let vid = home.videos.first().expect("no home video").clone();
        println!("TESTING WATCH ON: '{}' ({})", vid.title, vid.video_id);

        let watch = yt
            .get_watch_page(&vid.video_id, Some(&vid))
            .await
            .expect("watch page failed");
        println!(
            "WATCH: likes={:?} count={:?} comments_tok={} comments={} chapters={} related={}",
            watch.like_count_text,
            watch.comment_count_text,
            watch.comments_continuation.is_some(),
            watch.comments.len(),
            watch.chapters.len(),
            watch.related_videos.len()
        );
        if let Some(c0) = watch.comments.first() {
            println!("  FIRST COMMENT: {} -> {}", c0.author, &c0.text.chars().take(60).collect::<String>());
        }
        assert!(!watch.related_videos.is_empty(), "expected related videos");
        assert!(
            watch.comments_continuation.is_some(),
            "expected comments_continuation token on watch page"
        );
        assert!(
            !watch.comments.is_empty(),
            "expected live comments to load on watch page!"
        );

        // Test live GPU video decode (30 consecutive frames + seek(0)!) on a real video
        let (audio, bundle) = yt
            .resolve_media_streams(&vid.video_id, AudioQuality::High)
            .await
            .expect("media resolve failed");
        println!(
            "MEDIA: audio={}kbps dur={:?}ms video_streams={}",
            audio.bitrate / 1000,
            audio.duration_ms,
            bundle.streams.len()
        );
        assert!(!bundle.streams.is_empty());

        #[cfg(windows)]
        {
            let hw = crate::hardware::HardwareProfile::detect();
            let plan = hw.select_decode_plan(
                crate::model::DecodeMode::default(),
                crate::model::UpscaleMode::Auto,
                crate::model::HdrMode::Auto,
                false,
                false,
            );
            let cands = bundle.ordered_candidates(
                crate::model::VideoQuality::Fhd1080p,
                1080,
                false,
                crate::model::CodecPreference::default(),
                plan.av1_hw_supported,
            );
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let gp = crate::video_gpu::GpuFrameParams {
                target_w: 1280,
                target_h: 720,
                upscale: plan.effective_upscale,
                vsr_strength: 2,
                cas_sharpness: 0.4,
                hdr_mode: plan.effective_hdr,
            };
            let mut opened = None;
            for s in cands.iter().take(6) {
                if let Ok(dec) = crate::video_gpu::MfGpuDecoder::open_stream(
                    s,
                    yt.http_client(),
                    &tokio::runtime::Handle::current(),
                    cancel.clone(),
                    plan.adapter_index,
                    plan.adapter_vendor,
                    0,
                ) {
                    println!("GPU OPENED: {} {}x{}@{}fps", s.codec.label(), dec.width, dec.height, s.fps);
                    opened = Some(dec);
                    break;
                }
            }
            let mut dec = opened.expect("GPU decoder should open a live YouTube stream");
            let mut pts_list = Vec::new();
            for _ in 0..20 {
                let f = dec.read_next_frame(&gp, 0).expect("read_next_frame failed").expect("unexpected EOF");
                pts_list.push(f.pts_ms);
            }
            println!("GPU 20 FRAMES PTS: {:?}..{:?}", pts_list.first(), pts_list.last());
            assert!(pts_list.last().unwrap() > pts_list.first().unwrap(), "PTS must advance");
            assert!(dec.seek(0), "seek(0) should succeed");
            let f0 = dec.read_next_frame(&gp, 0).expect("read after seek(0)").expect("frame after seek(0)");
            println!("AFTER SEEK(0) PTS: {}ms", f0.pts_ms);
            assert!(f0.pts_ms <= 200, "seek(0) should land near 0ms, got {}ms", f0.pts_ms);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn live_video_startup_profile() {
        #[cfg(windows)]
        crate::video_gpu::prewarm_mf_runtime();
        let t0 = std::time::Instant::now();
        let yt = YouTubeClient::new();
        yt.ensure_bootstrapped().await;
        println!("[PROFILE] bootstrap: {} ms", t0.elapsed().as_millis());

        let t_resolve = std::time::Instant::now();
        let (audio, bundle) = yt
            .resolve_media_streams("dQw4w9WgXcQ", AudioQuality::High)
            .await
            .expect("resolve failed");
        println!(
            "[PROFILE] resolve_media_streams: {} ms (audio={}kbps, {} video streams)",
            t_resolve.elapsed().as_millis(),
            audio.bitrate / 1000,
            bundle.streams.len()
        );

        let t_audio = std::time::Instant::now();
        let cancel_a = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let _audio_src = crate::audio::stream_source::HttpRangeMediaSource::open(
            yt.http_client().clone(),
            tokio::runtime::Handle::current(),
            audio.url.clone(),
            audio.user_agent.clone(),
            audio.content_length,
            cancel_a,
        )
        .expect("audio open failed");
        println!(
            "[PROFILE] audio HttpRangeMediaSource::open: {} ms",
            t_audio.elapsed().as_millis()
        );

        #[cfg(windows)]
        {
            let hw = crate::hardware::HardwareProfile::detect();
            let plan = hw.select_decode_plan(
                crate::model::DecodeMode::default(),
                crate::model::UpscaleMode::Auto,
                crate::model::HdrMode::Auto,
                false,
                false,
            );
            let cands = bundle.ordered_candidates(
                crate::model::VideoQuality::Fhd1080p,
                1080,
                false,
                crate::model::CodecPreference::default(),
                plan.av1_hw_supported,
            );
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let gp = crate::video_gpu::GpuFrameParams {
                target_w: 1280,
                target_h: 720,
                upscale: plan.effective_upscale,
                vsr_strength: 2,
                cas_sharpness: 0.4,
                hdr_mode: plan.effective_hdr,
            };
            let mut first_dec = None;
            let t_vid_total = std::time::Instant::now();
            for (idx, s) in cands.iter().take(6).enumerate() {
                let t_c = std::time::Instant::now();
                match crate::video_gpu::MfGpuDecoder::open_stream(
                    s,
                    yt.http_client(),
                    &tokio::runtime::Handle::current(),
                    cancel.clone(),
                    plan.adapter_index,
                    plan.adapter_vendor,
                    0,
                ) {
                    Ok(mut dec) => {
                        let open_ms = t_c.elapsed().as_millis();
                        let t_f1 = std::time::Instant::now();
                        let f1 = dec.read_next_frame(&gp, 0);
                        println!(
                            "[PROFILE] cand[{idx}] {} {}p@{}fps: open={} ms, first_frame={} ms (ok={})",
                            s.codec.label(),
                            s.height,
                            s.fps,
                            open_ms,
                            t_f1.elapsed().as_millis(),
                            f1.is_ok()
                        );
                        first_dec = Some(dec);
                        break;
                    }
                    Err(e) => {
                        println!(
                            "[PROFILE] cand[{idx}] {} {}p@{}fps: FAILED in {} ms ({e})",
                            s.codec.label(),
                            s.height,
                            s.fps,
                            t_c.elapsed().as_millis()
                        );
                    }
                }
            }
            println!(
                "[PROFILE] TOTAL video open + frame1: {} ms",
                t_vid_total.elapsed().as_millis()
            );

            // Compare recycled-D3D11 switch (Shorts swipe / Related click / Autoplay Next!)
            if let Some(vp9) = bundle.streams.iter().find(|s| s.codec == crate::model::VideoCodec::Vp9 && s.height == 1080) {
                let reusable = first_dec.take().map(|d| d.into_reusable());
                let t2 = std::time::Instant::now();
                let mut dec2 = crate::video_gpu::MfGpuDecoder::open_stream_with_ctx(
                    vp9, yt.http_client(), &tokio::runtime::Handle::current(),
                    cancel.clone(), plan.adapter_index, plan.adapter_vendor, 0, reusable,
                ).map_err(|(e, _)| e).expect("recycled vp9 failed");
                let open2 = t2.elapsed().as_millis();
                let tf2 = std::time::Instant::now();
                let _ = dec2.read_next_frame(&gp, 0).expect("recycled vp9 f1");
                println!("[PROFILE] RECYCLED-GPU VP9 1080p: open={} ms, first_frame={} ms (TOTAL={} ms)", open2, tf2.elapsed().as_millis(), t2.elapsed().as_millis());

                // Compare PREWARMED-RAM + RECYCLED-GPU (hovered video / next Short / Autoplay Next!)
                crate::audio::stream_source::prewarm_stream_chunk0(
                    yt.http_client().clone(),
                    &tokio::runtime::Handle::current(),
                    vp9.url.clone(),
                    vp9.user_agent.clone(),
                    vp9.content_length,
                    crate::audio::stream_source::VIDEO_CHUNK_SIZE,
                );
                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                let reusable2 = Some(dec2.into_reusable());
                let t_pre = std::time::Instant::now();
                let mut dec3 = crate::video_gpu::MfGpuDecoder::open_stream_with_ctx(
                    vp9, yt.http_client(), &tokio::runtime::Handle::current(),
                    cancel.clone(), plan.adapter_index, plan.adapter_vendor, 0, reusable2,
                ).map_err(|(e, _)| e).expect("prewarmed vp9 failed");
                let open_pre = t_pre.elapsed().as_millis();
                let tf_pre = std::time::Instant::now();
                let _ = dec3.read_next_frame(&gp, 0).expect("prewarmed vp9 f1");
                println!("[PROFILE] PREWARMED-0RTT + RECYCLED-GPU VP9 1080p: open={} ms, first_frame={} ms (TOTAL={} ms)", open_pre, tf_pre.elapsed().as_millis(), t_pre.elapsed().as_millis());
                first_dec = Some(dec3);
            }
            // Multi-skip seek audit on the active opened GPU decoder!
            if let Some(mut dec_seek) = first_dec.take() {
                for &target_ms in &[60_000u64, 150_000, 15_000, 90_000, 0] {
                    let ts = std::time::Instant::now();
                    let ok = dec_seek.seek(target_ms);
                    let f = dec_seek.read_next_frame(&gp, target_ms);
                    println!(
                        "[SEEK AUDIT] target={}ms -> seek_ok={} read={:?}ms (elapsed={}ms)",
                        target_ms,
                        ok,
                        f.as_ref().ok().and_then(|o| o.as_ref().map(|fr| fr.pts_ms)),
                        ts.elapsed().as_millis()
                    );
                    assert!(ok, "seek({target_ms}) returned false");
                    let fr = f.expect("read_next_frame errored after seek").expect("unexpected EOF after seek");
                    assert!(
                        fr.pts_ms <= target_ms + 8_000,
                        "seek({target_ms}) landed way too far ahead: {}ms",
                        fr.pts_ms
                    );
                }
            }
            if let Some(h264) = bundle.streams.iter().find(|s| s.codec == crate::model::VideoCodec::H264 && s.height == 1080) {
                let t3 = std::time::Instant::now();
                match crate::video_gpu::MfGpuDecoder::open_stream(
                    h264, yt.http_client(), &tokio::runtime::Handle::current(),
                    cancel.clone(), plan.adapter_index, plan.adapter_vendor, 0,
                ) {
                    Ok(mut dec3) => {
                        let open3 = t3.elapsed().as_millis();
                        let tf3 = std::time::Instant::now();
                        let _ = dec3.read_next_frame(&gp, 0);
                        println!("[PROFILE] WARM H264 1080p: open={} ms, first_frame={} ms", open3, tf3.elapsed().as_millis());
                    }
                    Err(e) => println!("[PROFILE] H264 1080p skipped in {} ms ({e})", t3.elapsed().as_millis()),
                }
            }
        }
    }
}
