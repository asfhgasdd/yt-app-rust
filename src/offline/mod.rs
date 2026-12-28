#![allow(dead_code)]
use crate::model::{DownloadStatus, ResolvedStream, ResolvedVideoStream, VideoItem};
use crossbeam_channel::{unbounded, Receiver, Sender};
use futures_util::StreamExt;
use parking_lot::RwLock;
use reqwest::header::USER_AGENT;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone)]
pub enum OfflineEvent {
    Progress {
        video_id: String,
        status: DownloadStatus,
    },
    LibraryUpdated,
}

pub struct OfflineManager {
    download_dir: Arc<RwLock<PathBuf>>,
    videos: Arc<RwLock<Vec<VideoItem>>>,
    statuses: Arc<RwLock<HashMap<String, DownloadStatus>>>,
    active_items: Arc<RwLock<HashMap<String, VideoItem>>>,
    event_tx: Sender<OfflineEvent>,
    event_rx: Receiver<OfflineEvent>,
}

impl OfflineManager {
    pub fn new(download_dir: PathBuf) -> Self {
        let (event_tx, event_rx) = unbounded();
        let mgr = Self {
            download_dir: Arc::new(RwLock::new(download_dir)),
            videos: Arc::new(RwLock::new(Vec::new())),
            statuses: Arc::new(RwLock::new(HashMap::new())),
            active_items: Arc::new(RwLock::new(HashMap::new())),
            event_tx,
            event_rx,
        };
        mgr.rescan();
        mgr
    }

    pub fn download_dir(&self) -> PathBuf {
        self.download_dir.read().clone()
    }

    pub fn set_download_dir(&self, dir: PathBuf) {
        *self.download_dir.write() = dir;
        self.rescan();
    }

    pub fn try_recv_event(&self) -> Option<OfflineEvent> {
        self.event_rx.try_recv().ok()
    }

    pub fn videos(&self) -> Vec<VideoItem> {
        self.videos.read().clone()
    }

    pub fn is_downloaded(&self, video_id: &str) -> bool {
        self.videos
            .read()
            .iter()
            .any(|v| v.video_id == video_id && v.is_offline_available())
    }

    pub fn status_of(&self, video_id: &str) -> Option<DownloadStatus> {
        self.statuses.read().get(video_id).cloned()
    }

    /// Return all currently queued, downloading, or failed downloads so the Downloads page
    /// displays live progress bars & byte counters in real time!
    pub fn active_downloads(&self) -> Vec<(VideoItem, DownloadStatus)> {
        let statuses = self.statuses.read();
        let items = self.active_items.read();
        let mut out = Vec::new();
        for (vid, st) in statuses.iter() {
            if !matches!(st, DownloadStatus::Completed) {
                if let Some(item) = items.get(vid) {
                    out.push((item.clone(), st.clone()));
                }
            }
        }
        out
    }

    pub fn total_bytes(&self) -> u64 {
        self.videos
            .read()
            .iter()
            .filter_map(|v| v.file_size_bytes)
            .sum()
    }

    pub fn rescan(&self) {
        let dir = self.download_dir();
        let _ = fs::create_dir_all(&dir);
        let mut found = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("json") {
                    if let Ok(raw) = fs::read_to_string(&p) {
                        if let Ok(mut item) = serde_json::from_str::<VideoItem>(&raw) {
                            if item.is_offline_available() {
                                let size = item
                                    .local_video_path
                                    .as_ref()
                                    .and_then(|vp| fs::metadata(vp).ok().map(|m| m.len()))
                                    .unwrap_or(0)
                                    + item
                                        .local_audio_path
                                        .as_ref()
                                        .and_then(|ap| fs::metadata(ap).ok().map(|m| m.len()))
                                        .unwrap_or(0);
                                item.file_size_bytes = Some(size);
                                found.push(item);
                            }
                        }
                    }
                }
            }
        }
        *self.videos.write() = found;
        let _ = self.event_tx.send(OfflineEvent::LibraryUpdated);
    }

    pub fn delete_download(&self, video_id: &str) -> Result<(), String> {
        let item_opt = self
            .videos
            .read()
            .iter()
            .find(|v| v.video_id == video_id)
            .cloned();
        if let Some(item) = item_opt {
            if let Some(ref vp) = item.local_video_path {
                let _ = fs::remove_file(vp);
            }
            if let Some(ref ap) = item.local_audio_path {
                let _ = fs::remove_file(ap);
            }
            if let Some(ref tp) = item.local_thumb_path {
                let _ = fs::remove_file(tp);
            }
            let meta = self.download_dir().join(format!("{}.json", sanitize_filename(video_id)));
            let _ = fs::remove_file(meta);
        }
        self.statuses.write().remove(video_id);
        self.rescan();
        Ok(())
    }

    /// Download video + audio + thumbnail cleanly in background for offline playback!
    pub fn enqueue_download(
        &self,
        rt: &tokio::runtime::Handle,
        http: reqwest::Client,
        video: VideoItem,
        audio_stream: ResolvedStream,
        video_stream: Option<ResolvedVideoStream>,
    ) {
        let vid = video.video_id.clone();
        self.statuses
            .write()
            .insert(vid.clone(), DownloadStatus::Queued);
        self.active_items.write().insert(vid.clone(), video.clone());
        let dir = self.download_dir();
        let statuses = Arc::clone(&self.statuses);
        let active_items = Arc::clone(&self.active_items);
        let tx = self.event_tx.clone();
        let videos_ref = Arc::clone(&self.videos);

        rt.spawn(async move {
            let _ = fs::create_dir_all(&dir);
            let safe_id = sanitize_filename(&vid);
            let audio_path = dir.join(format!("{safe_id}.{}", audio_stream.extension));
            let thumb_path = dir.join(format!("{safe_id}.jpg"));
            let video_path = video_stream.as_ref().map(|vs| {
                let ext = if vs.mime_type.contains("webm") { "webm" } else { "mp4" };
                dir.join(format!("{safe_id}.video.{ext}"))
            });

            let total_est = audio_stream.content_length.unwrap_or(0)
                + video_stream
                    .as_ref()
                    .and_then(|v| v.content_length)
                    .unwrap_or(0);
            let mut downloaded_total = 0u64;

            // 1. Download audio stream
            if let Err(e) = download_to_file(
                &http,
                &audio_stream.url,
                &audio_stream.user_agent,
                &audio_path,
                &mut downloaded_total,
                total_est,
                &vid,
                &statuses,
                &tx,
            )
            .await
            {
                let st = DownloadStatus::Failed(e);
                statuses.write().insert(vid.clone(), st.clone());
                let _ = tx.send(OfflineEvent::Progress {
                    video_id: vid,
                    status: st,
                });
                return;
            }

            // 2. Download video stream (if provided)
            if let (Some(vs), Some(ref vp)) = (&video_stream, &video_path) {
                if let Err(e) = download_to_file(
                    &http,
                    &vs.url,
                    &vs.user_agent,
                    vp,
                    &mut downloaded_total,
                    total_est,
                    &vid,
                    &statuses,
                    &tx,
                )
                .await
                {
                    let st = DownloadStatus::Failed(e);
                    statuses.write().insert(vid.clone(), st.clone());
                    let _ = tx.send(OfflineEvent::Progress {
                        video_id: vid,
                        status: st,
                    });
                    return;
                }
            }

            // 3. Download thumbnail (best effort)
            let mut saved_thumb = None;
            if let Some(ref turl) = video.thumbnail_url {
                if let Ok(resp) = http.get(turl).send().await {
                    if let Ok(bytes) = resp.bytes().await {
                        if fs::write(&thumb_path, &bytes).is_ok() {
                            saved_thumb = Some(thumb_path);
                        }
                    }
                }
            }

            let mut saved = video;
            saved.local_audio_path = Some(audio_path);
            saved.local_video_path = video_path;
            saved.local_thumb_path = saved_thumb;
            saved.file_size_bytes = Some(downloaded_total);

            let meta_path = dir.join(format!("{safe_id}.json"));
            if let Ok(json) = serde_json::to_string_pretty(&saved) {
                let _ = fs::write(meta_path, json);
            }

            {
                let mut list = videos_ref.write();
                list.retain(|v| v.video_id != vid);
                list.push(saved);
            }
            statuses.write().insert(vid.clone(), DownloadStatus::Completed);
            active_items.write().remove(&vid);
            let _ = tx.send(OfflineEvent::Progress {
                video_id: vid,
                status: DownloadStatus::Completed,
            });
            let _ = tx.send(OfflineEvent::LibraryUpdated);
        });
    }
}

#[allow(clippy::too_many_arguments)]
async fn download_to_file(
    http: &reqwest::Client,
    url: &str,
    ua: &str,
    dest: &Path,
    downloaded_total: &mut u64,
    total_est: u64,
    vid: &str,
    statuses: &Arc<RwLock<HashMap<String, DownloadStatus>>>,
    tx: &Sender<OfflineEvent>,
) -> Result<(), String> {
    let resp = http
        .get(url)
        .header(USER_AGENT, ua)
        .send()
        .await
        .map_err(|e| format!("Download HTTP error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| format!("Create file failed: {e}"))?;
    let mut stream = resp.bytes_stream();
    let mut last_notify = 0u64;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Stream read failed: {e}"))?;
        file.write_all(&bytes)
            .await
            .map_err(|e| format!("Disk write failed: {e}"))?;
        *downloaded_total += bytes.len() as u64;
        if *downloaded_total - last_notify >= 128 * 1024 {
            last_notify = *downloaded_total;
            let st = DownloadStatus::Downloading {
                downloaded: *downloaded_total,
                total: if total_est > 0 { Some(total_est) } else { None },
            };
            statuses.write().insert(vid.to_string(), st.clone());
            let _ = tx.send(OfflineEvent::Progress {
                video_id: vid.to_string(),
                status: st,
            });
        }
    }
    let _ = file.flush().await;
    Ok(())
}

pub fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            other => other,
        })
        .collect()
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
