use parking_lot::{Condvar, Mutex};
use reqwest::header::{RANGE, USER_AGENT};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use symphonia::core::io::MediaSource;

pub const AUDIO_CHUNK_SIZE: u64 = 128 * 1024; // 128 KB (~8s of 128 kbps AAC in 1 single H2 request)
pub const VIDEO_CHUNK_SIZE: u64 = 512 * 1024; // 512 KB (8x fewer HTTP requests on 1080p60/4K60, full header+GOP in 1 RTT!)
const CHUNK_SIZE: u64 = AUDIO_CHUNK_SIZE;
const MAX_CACHED_CHUNKS: usize = 48; // ~6 MB RAM max for audio stream
const PREFETCH_AHEAD: u64 = 6; // Keep next 6 chunks (~48s of audio) prefetched over warm H2 connection

struct PrewarmedEntry {
    chunk0: Vec<u8>,
    tail_chunk: Option<(u64, Vec<u8>)>,
    total_len: u64,
    chunk_size: u64,
    fetched_at: Instant,
}

#[derive(Default)]
struct PrewarmCache {
    entries: HashMap<String, PrewarmedEntry>,
    in_flight: HashSet<String>,
}

fn prewarm_cache() -> &'static Mutex<PrewarmCache> {
    static CACHE: OnceLock<Mutex<PrewarmCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(PrewarmCache::default()))
}

/// Speculatively pre-download chunk 0 (128 KB) of an upcoming audio or video stream into a
/// bounded RAM cache (max 8 entries = ~1 MB RAM, 5-min TTL) so clicking a hovered video,
/// swiping Shorts, or Autoplay Next starts with **0 ms network wait**!
pub fn prewarm_stream_chunk0(
    client: reqwest::Client,
    rt: &tokio::runtime::Handle,
    url: String,
    user_agent: String,
    known_len: Option<u64>,
    chunk_size: u64,
) {
    {
        let mut cache = prewarm_cache().lock();
        if let Some(e) = cache.entries.get(&url) {
            if e.fetched_at.elapsed() < Duration::from_secs(300) && e.chunk_size == chunk_size {
                return;
            }
        }
        if !cache.in_flight.insert(url.clone()) {
            return;
        }
    }

    let cancel = Arc::new(AtomicBool::new(false));
    rt.spawn(async move {
        let known_u64 = known_len.unwrap_or(0);
        let tail_idx_opt = if known_u64 > chunk_size {
            let last = (known_u64 - 1) / chunk_size;
            if last > 0 { Some(last) } else { None }
        } else {
            None
        };

        // Fetch chunk 0 AND tail chunk (WebM Cues / MP4 moov) CONCURRENTLY in 1 RTT over HTTP/2!
        let (res0, res_tail) = if let Some(last_idx) = tail_idx_opt {
            let f0 = fetch_chunk_async(&client, &url, &user_agent, 0, chunk_size, known_u64, &cancel);
            let ft = fetch_chunk_async(&client, &url, &user_agent, last_idx, chunk_size, known_u64, &cancel);
            let (r0, rt_res) = tokio::join!(f0, ft);
            (r0, Some((last_idx, rt_res)))
        } else {
            let r0 = fetch_chunk_async(&client, &url, &user_agent, 0, chunk_size, known_u64, &cancel).await;
            (r0, None)
        };

        if let Ok((bytes, discovered_total)) = res0 {
            if !bytes.is_empty() {
                let total_len = discovered_total
                    .or(known_len)
                    .unwrap_or(bytes.len() as u64);
                let tail_chunk = res_tail.and_then(|(idx, r)| {
                    r.ok().filter(|(b, _)| !b.is_empty()).map(|(b, _)| (idx, b))
                });
                let mut cache = prewarm_cache().lock();
                while cache.entries.len() >= 4 {
                    if let Some(oldest) = cache
                        .entries
                        .iter()
                        .min_by_key(|(_, e)| e.fetched_at)
                        .map(|(k, _)| k.clone())
                    {
                        cache.entries.remove(&oldest);
                    } else {
                        break;
                    }
                }
                cache.entries.insert(
                    url.clone(),
                    PrewarmedEntry {
                        chunk0: bytes,
                        tail_chunk,
                        total_len,
                        chunk_size,
                        fetched_at: Instant::now(),
                    },
                );
            }
        }
        prewarm_cache().lock().in_flight.remove(&url);
    });
}

fn take_prewarmed_chunks(url: &str, chunk_size: u64) -> Option<(Vec<u8>, Option<(u64, Vec<u8>)>, u64)> {
    let mut cache = prewarm_cache().lock();
    let e = cache.entries.remove(url)?;
    if e.fetched_at.elapsed() < Duration::from_secs(300) && e.chunk_size == chunk_size {
        Some((e.chunk0, e.tail_chunk, e.total_len))
    } else {
        None
    }
}

struct ChunkStore {
    chunks: HashMap<u64, Vec<u8>>,
    lru: VecDeque<u64>,
    /// Maps in-flight `chunk_idx -> seek_epoch` so stale prefetches from before a seek
    /// never block concurrency slots for the new seek target!
    in_flight: HashMap<u64, u64>,
    errors: HashMap<u64, (io::ErrorKind, String)>,
    total_len: u64,
    active_chunk: u64,
}

/// Seekable HTTP Range-backed MediaSource with **asynchronous lookahead prefetching**
/// and **seek-epoch priority cancellation**.
pub struct HttpRangeMediaSource {
    client: reqwest::Client,
    rt: tokio::runtime::Handle,
    url: String,
    user_agent: String,
    pos: u64,
    chunk_size: u64,
    max_cached_chunks: usize,
    prefetch_ahead: u64,
    max_concurrent: usize,
    store: Arc<(Mutex<ChunkStore>, Condvar)>,
    buffered_frac_bits: Arc<AtomicU32>,
    seek_epoch: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}

impl HttpRangeMediaSource {
    pub fn open(
        client: reqwest::Client,
        rt: tokio::runtime::Handle,
        url: String,
        user_agent: String,
        known_len: Option<u64>,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        Self::open_with_tuning(
            client,
            rt,
            url,
            user_agent,
            known_len,
            cancel,
            CHUNK_SIZE,
            MAX_CACHED_CHUNKS,
            PREFETCH_AHEAD,
            3,
        )
    }

    /// High-throughput streaming tuning for 1080p/1440p/4K60 HDR/8K video streams:
    /// 512 KB chunks, 6 concurrent HTTP/2 streams, 12-chunk (6 MB) lookahead, 32 MB LRU cache.
    pub fn open_for_video(
        client: reqwest::Client,
        rt: tokio::runtime::Handle,
        url: String,
        user_agent: String,
        known_len: Option<u64>,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        Self::begin_open_for_video(client, rt, url, user_agent, known_len, cancel).finish_open()
    }

    /// Non-blocking start for video streams: spawns chunk 0 on Tokio immediately so the caller
    /// can initialize D3D11/DXGI in parallel while chunk 0 flies over the network, then call `finish_open()`.
    pub fn begin_open_for_video(
        client: reqwest::Client,
        rt: tokio::runtime::Handle,
        url: String,
        user_agent: String,
        known_len: Option<u64>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        let src = Self::new_unopened(
            client,
            rt,
            url,
            user_agent,
            known_len,
            cancel,
            VIDEO_CHUNK_SIZE,
            64,
            12,
            6,
        );
        // Spawn chunk 0 AND tail chunk (WebM Cues / MP4 moov) concurrently over HTTP/2
        // if not already prewarmed in RAM, so MF container open completes in 1 single RTT!
        let (has_0, total_len) = {
            let st = src.store.0.lock();
            (st.chunks.contains_key(&0), st.total_len)
        };
        if !has_0 {
            src.spawn_chunk_fetch(0, true);
        }
        if total_len > VIDEO_CHUNK_SIZE {
            let last_idx = (total_len - 1) / VIDEO_CHUNK_SIZE;
            if last_idx > 0 && !src.store.0.lock().chunks.contains_key(&last_idx) {
                src.spawn_chunk_fetch(last_idx, true);
            }
        }
        src
    }

    #[allow(clippy::too_many_arguments)]
    fn new_unopened(
        client: reqwest::Client,
        rt: tokio::runtime::Handle,
        url: String,
        user_agent: String,
        known_len: Option<u64>,
        cancel: Arc<AtomicBool>,
        chunk_size: u64,
        max_cached_chunks: usize,
        prefetch_ahead: u64,
        max_concurrent: usize,
    ) -> Self {
        let mut chunks = HashMap::new();
        let mut lru = VecDeque::new();
        let mut total_len = known_len.unwrap_or(0);
        if let Some((pre_bytes, pre_tail, pre_total)) = take_prewarmed_chunks(&url, chunk_size) {
            chunks.insert(0, pre_bytes);
            lru.push_back(0);
            if let Some((tail_idx, tail_bytes)) = pre_tail {
                chunks.insert(tail_idx, tail_bytes);
                lru.push_back(tail_idx);
            }
            if pre_total > 0 {
                total_len = pre_total;
            }
        }
        let store = Arc::new((
            Mutex::new(ChunkStore {
                chunks,
                lru,
                in_flight: HashMap::new(),
                errors: HashMap::new(),
                total_len,
                active_chunk: 0,
            }),
            Condvar::new(),
        ));

        let buffered_frac_bits = Arc::new(AtomicU32::new(0.0_f32.to_bits()));
        let seek_epoch = Arc::new(AtomicU64::new(0));
        let src = Self {
            client,
            rt,
            url,
            user_agent,
            pos: 0,
            chunk_size,
            max_cached_chunks,
            prefetch_ahead,
            max_concurrent,
            store,
            buffered_frac_bits,
            seek_epoch,
            cancel,
        };
        src.update_buffered_metric();
        src
    }

    pub fn buffered_fraction_handle(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.buffered_frac_bits)
    }

    fn update_buffered_metric(&self) {
        let st = self.store.0.lock();
        update_buffered_atomic(&st, self.chunk_size, &self.buffered_frac_bits);
    }

    #[allow(clippy::too_many_arguments)]
    fn open_with_tuning(
        client: reqwest::Client,
        rt: tokio::runtime::Handle,
        url: String,
        user_agent: String,
        known_len: Option<u64>,
        cancel: Arc<AtomicBool>,
        chunk_size: u64,
        max_cached_chunks: usize,
        prefetch_ahead: u64,
        max_concurrent: usize,
    ) -> Result<Self, String> {
        Self::new_unopened(
            client,
            rt,
            url,
            user_agent,
            known_len,
            cancel,
            chunk_size,
            max_cached_chunks,
            prefetch_ahead,
            max_concurrent,
        )
        .finish_open()
    }

    /// Wait for chunk 0 to arrive, then multiplex lookahead + tail chunk over the warm HTTP/2 connection.
    pub fn finish_open(mut self) -> Result<Self, String> {
        // Fetch chunk 0 first on a single connection so TLS+HTTP/2 is established cleanly
        // without triggering googlevideo.com concurrent-connection throttling!
        self.ensure_chunk(0)
            .map_err(|e| format!("Failed opening stream: {e}"))?;

        let discovered_total = {
            let mut st = self.store.0.lock();
            if st.total_len == 0 {
                if let Some(first) = st.chunks.get(&0) {
                    st.total_len = first.len() as u64;
                }
            }
            st.total_len
        };
        // Now that the HTTP/2 connection is warm, multiplex lookahead + tail chunk (WebM Cues / MP4 moov)!
        self.schedule_prefetch_from(0);
        if discovered_total > self.chunk_size {
            let last_chunk = (discovered_total - 1) / self.chunk_size;
            if last_chunk > self.prefetch_ahead {
                self.spawn_chunk_fetch(last_chunk, true);
            }
        }
        Ok(self)
    }

    fn total_len(&self) -> u64 {
        self.store.0.lock().total_len
    }

    /// Spawn background prefetch tasks for the next `prefetch_ahead` chunks beyond `cur_chunk`,
    /// counting only in-flight tasks from the current `seek_epoch` so seeks NEVER stall behind
    /// old prefetches!
    fn schedule_prefetch_from(&self, cur_chunk: u64) {
        if self.cancel.load(Ordering::Relaxed) {
            return;
        }
        let cur_epoch = self.seek_epoch.load(Ordering::Relaxed);
        let (total_len, active_in_flight) = {
            let st = self.store.0.lock();
            let count = st.in_flight.values().filter(|&&ep| ep == cur_epoch).count();
            (st.total_len, count)
        };
        if active_in_flight >= self.max_concurrent {
            return;
        }
        let mut budget = self.max_concurrent.saturating_sub(active_in_flight);
        for delta in 1..=self.prefetch_ahead {
            if budget == 0 {
                break;
            }
            let next_idx = cur_chunk + delta;
            if total_len > 0 && next_idx * self.chunk_size >= total_len {
                break;
            }
            if self.spawn_chunk_fetch(next_idx, false) {
                budget -= 1;
            }
        }
    }

    /// Ensure chunk `chunk_idx` is cached, spawning its fetch if needed and waiting on the
    /// condvar (never blocking other prefetches, and waking immediately on cancel).
    fn ensure_chunk(&mut self, chunk_idx: u64) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Stream cancelled"));
        }

        let jumped = {
            let mut st = self.store.0.lock();
            let prev = st.active_chunk;
            let did_jump = chunk_idx.abs_diff(prev) > 2;
            if did_jump {
                self.seek_epoch.fetch_add(1, Ordering::Relaxed);
            }
            st.active_chunk = chunk_idx;
            update_buffered_atomic(&st, self.chunk_size, &self.buffered_frac_bits);
            if st.chunks.contains_key(&chunk_idx) {
                touch_chunk_lru(&mut st.lru, chunk_idx);
                return Ok(());
            }
            if st.total_len > 0 && chunk_idx * self.chunk_size >= st.total_len {
                return Ok(());
            }
            // Clear any stale error from a prior attempt on this chunk
            st.errors.remove(&chunk_idx);
            did_jump
        };

        // Always prioritize the directly demanded chunk (immune to epoch cancellation)
        self.spawn_chunk_fetch(chunk_idx, true);
        if jumped {
            // Immediately pipeline the next chunks right after the seek target in parallel!
            self.schedule_prefetch_from(chunk_idx);
        }

        let (lock, cv) = &*self.store;
        let mut st = lock.lock();
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "Stream cancelled"));
            }
            if st.chunks.contains_key(&chunk_idx) {
                touch_chunk_lru(&mut st.lru, chunk_idx);
                return Ok(());
            }
            if let Some((kind, msg)) = st.errors.remove(&chunk_idx) {
                return Err(io::Error::new(kind, msg));
            }
            if !st.in_flight.contains_key(&chunk_idx) {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Chunk fetch finished without data",
                ));
            }
            cv.wait_for(&mut st, std::time::Duration::from_millis(80));
        }
    }

    /// Returns `true` if a new fetch task was spawned (false if already cached or in-flight).
    fn spawn_chunk_fetch(&self, chunk_idx: u64, urgent: bool) -> bool {
        let my_epoch = self.seek_epoch.load(Ordering::Relaxed);
        let known_total = {
            let mut st = self.store.0.lock();
            if st.chunks.contains_key(&chunk_idx) || st.in_flight.contains_key(&chunk_idx) {
                return false;
            }
            if st.total_len > 0 && chunk_idx * self.chunk_size >= st.total_len {
                return false;
            }
            st.in_flight.insert(chunk_idx, my_epoch);
            st.errors.remove(&chunk_idx);
            st.total_len
        };

        let client = self.client.clone();
        let url = self.url.clone();
        let ua = self.user_agent.clone();
        let store = Arc::clone(&self.store);
        let buffered_frac_bits = Arc::clone(&self.buffered_frac_bits);
        let seek_epoch = Arc::clone(&self.seek_epoch);
        let cancel = Arc::clone(&self.cancel);
        let chunk_size = self.chunk_size;
        let max_cached_chunks = self.max_cached_chunks;

        self.rt.spawn(async move {
            // Drop stale non-urgent prefetches immediately if the user already seeked elsewhere
            if !urgent && seek_epoch.load(Ordering::Relaxed) != my_epoch {
                let (lock, cv) = &*store;
                lock.lock().in_flight.remove(&chunk_idx);
                cv.notify_all();
                return;
            }
            let res = fetch_chunk_async(
                &client,
                &url,
                &ua,
                chunk_idx,
                chunk_size,
                known_total,
                &cancel,
            )
            .await;
            let (lock, cv) = &*store;
            let mut st = lock.lock();
            st.in_flight.remove(&chunk_idx);
            match res {
                Ok((assembled, discovered_total)) => {
                    if let Some(tot) = discovered_total {
                        if tot > 0 {
                            st.total_len = tot;
                        }
                    }
                    // Evict oldest chunk that isn't currently active or just fetched
                    while st.lru.len() >= max_cached_chunks {
                        let victim = st
                            .lru
                            .iter()
                            .copied()
                            .find(|&id| id != st.active_chunk && id != chunk_idx);
                        if let Some(evict) = victim {
                            st.lru.retain(|&id| id != evict);
                            st.chunks.remove(&evict);
                        } else {
                            break;
                        }
                    }
                    st.chunks.insert(chunk_idx, assembled);
                    touch_chunk_lru(&mut st.lru, chunk_idx);
                    update_buffered_atomic(&st, chunk_size, &buffered_frac_bits);
                }
                Err(e) => {
                    st.errors.insert(chunk_idx, (e.kind(), e.to_string()));
                }
            }
            cv.notify_all();
        });
        true
    }
}

fn update_buffered_atomic(st: &ChunkStore, chunk_size: u64, out: &AtomicU32) {
    if st.total_len == 0 {
        return;
    }
    let mut hi = st.active_chunk;
    while st.chunks.contains_key(&(hi + 1)) {
        hi += 1;
    }
    let end_byte = if st.chunks.contains_key(&hi) {
        ((hi + 1) * chunk_size).min(st.total_len)
    } else {
        (st.active_chunk * chunk_size).min(st.total_len)
    };
    let frac = (end_byte as f32 / st.total_len as f32).clamp(0.0, 1.0);
    out.store(frac.to_bits(), Ordering::Relaxed);
}

fn touch_chunk_lru(lru: &mut VecDeque<u64>, chunk_idx: u64) {
    if lru.back() == Some(&chunk_idx) {
        return;
    }
    if let Some(pos) = lru.iter().position(|&id| id == chunk_idx) {
        lru.remove(pos);
    }
    lru.push_back(chunk_idx);
}

async fn fetch_chunk_async(
    client: &reqwest::Client,
    url: &str,
    ua: &str,
    chunk_idx: u64,
    chunk_size: u64,
    mut known_total: u64,
    cancel: &Arc<AtomicBool>,
) -> io::Result<(Vec<u8>, Option<u64>)> {
    let chunk_start = chunk_idx * chunk_size;
    if known_total > 0 && chunk_start >= known_total {
        return Ok((Vec::new(), Some(known_total)));
    }

    let mut assembled = Vec::with_capacity(chunk_size as usize);
    let mut discovered_total = if known_total > 0 {
        Some(known_total)
    } else {
        None
    };

    let mut sub_iters = 0usize;
    while sub_iters < 16 {
        sub_iters += 1;
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Stream cancelled"));
        }

        let target_len = if known_total > 0 {
            (known_total.saturating_sub(chunk_start)).min(chunk_size) as usize
        } else {
            chunk_size as usize
        };
        if assembled.len() >= target_len {
            break;
        }

        let req_start = chunk_start + assembled.len() as u64;
        let req_end = chunk_start + target_len as u64 - 1;
        if known_total > 0 && req_start >= known_total {
            break;
        }

        let (part, resp_total, was_full_200) =
            fetch_subrange_async(client, url, ua, req_start, req_end, cancel).await?;
        if let Some(tot) = resp_total {
            known_total = tot;
            discovered_total = Some(tot);
        }
        if part.is_empty() {
            break;
        }

        if was_full_200 && req_start == 0 {
            if known_total == 0 {
                known_total = part.len() as u64;
                discovered_total = Some(known_total);
            }
            let take = part.len().min(chunk_size as usize);
            assembled.extend_from_slice(&part[..take]);
            break;
        } else {
            let remaining = target_len.saturating_sub(assembled.len());
            let take = part.len().min(remaining);
            assembled.extend_from_slice(&part[..take]);
        }

        if known_total > 0 && (chunk_start + assembled.len() as u64) >= known_total {
            break;
        }
        if assembled.len() >= target_len {
            break;
        }
    }

    Ok((assembled, discovered_total))
}

async fn fetch_subrange_async(
    client: &reqwest::Client,
    url: &str,
    ua: &str,
    start: u64,
    end: u64,
    cancel: &Arc<AtomicBool>,
) -> io::Result<(Vec<u8>, Option<u64>, bool)> {
    // YouTube's googlevideo.com CDN rejects HTTP `Range:` headers at large seek offsets (>1MB)
    // with HTTP 403 Forbidden; official YouTube clients ALWAYS use the `&range=START-END` query param!
    let is_googlevideo = url.contains("googlevideo.com");
    let clen_from_url = if is_googlevideo {
        url.split(['?', '&'])
            .find_map(|kv| kv.strip_prefix("clen="))
            .and_then(|v| v.parse::<u64>().ok())
    } else {
        None
    };
    let req_url = if is_googlevideo {
        let sep = if url.contains('?') { '&' } else { '?' };
        format!("{url}{sep}range={start}-{end}")
    } else {
        url.to_string()
    };
    let range_header = format!("bytes={start}-{end}");
    let mut last_err = String::new();
    let mut got_403 = false;

    for attempt in 0..5u64 {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Stream cancelled"));
        }

        let mut req = client
            .get(&req_url)
            .header(USER_AGENT, ua)
            .timeout(std::time::Duration::from_secs(16));
        if !is_googlevideo {
            req = req.header(RANGE, &range_header);
        }
        let res = req.send().await;

        match res {
            Ok(resp) if resp.status().is_success() => {
                let is_200 = resp.status() == reqwest::StatusCode::OK;
                let was_full_200 = is_200 && !is_googlevideo;
                let content_range_total = if is_googlevideo {
                    clen_from_url
                } else {
                    resp.headers()
                        .get("content-range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.rsplit('/').next())
                        .and_then(|n| n.parse::<u64>().ok())
                        .or_else(|| if is_200 { resp.content_length() } else { None })
                };

                match resp.bytes().await {
                    Ok(b) if !b.is_empty() => {
                        return Ok((b.to_vec(), content_range_total, was_full_200));
                    }
                    Ok(_) => {
                        last_err = "Empty body returned by CDN".to_string();
                    }
                    Err(e) => {
                        last_err = format!("Body read failed: {e}");
                    }
                }
            }
            Ok(resp) => {
                let status = resp.status();
                if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::GONE {
                    got_403 = true;
                }
                last_err = format!("HTTP {status}");
            }
            Err(e) => {
                last_err = format!("HTTP send error: {e}");
            }
        }

        if attempt < 4 {
            let backoff_ms = 200 * (1u64 << attempt.min(3));
            tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
        }
    }

    let kind = if got_403 {
        io::ErrorKind::PermissionDenied
    } else {
        io::ErrorKind::ConnectionReset
    };
    Err(io::Error::new(kind, last_err))
}

impl Read for HttpRangeMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Stream cancelled"));
        }
        let total_len = self.total_len();
        if total_len > 0 && self.pos >= total_len {
            return Ok(0);
        }

        let chunk_idx = self.pos / self.chunk_size;
        let offset = (self.pos % self.chunk_size) as usize;

        self.ensure_chunk(chunk_idx)?;
        // Keep the next 2 chunks (~64 seconds of audio) downloading asynchronously ahead of playback!
        self.schedule_prefetch_from(chunk_idx);

        let copied = {
            let st = self.store.0.lock();
            if let Some(chunk) = st.chunks.get(&chunk_idx) {
                if offset < chunk.len() {
                    let avail = chunk.len() - offset;
                    let to_copy = avail.min(buf.len());
                    buf[..to_copy].copy_from_slice(&chunk[offset..offset + to_copy]);
                    Some(to_copy)
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some(n) = copied {
            self.pos += n as u64;
            return Ok(n);
        }

        // If we haven't reached total_len yet, drop any truncated chunk and re-fetch once
        let cur_total = self.total_len();
        if cur_total == 0 || self.pos < cur_total {
            {
                let mut st = self.store.0.lock();
                st.chunks.remove(&chunk_idx);
            }
            self.ensure_chunk(chunk_idx)?;
            let st = self.store.0.lock();
            if let Some(chunk) = st.chunks.get(&chunk_idx) {
                if offset < chunk.len() {
                    let avail = chunk.len() - offset;
                    let to_copy = avail.min(buf.len());
                    buf[..to_copy].copy_from_slice(&chunk[offset..offset + to_copy]);
                    self.pos += to_copy as u64;
                    return Ok(to_copy);
                }
            }
        }
        Ok(0)
    }
}

impl Seek for HttpRangeMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let total_len = self.total_len();
        let new_pos: i64 = match pos {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::Current(delta) => self.pos as i64 + delta,
            SeekFrom::End(delta) => total_len as i64 + delta,
        };
        if new_pos < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Seek before start of stream",
            ));
        }
        self.pos = new_pos as u64;
        // Proactively warm the target chunk on seek for snappy scrubbing
        let target_chunk = self.pos / self.chunk_size;
        self.spawn_chunk_fetch(target_chunk, true);
        Ok(self.pos)
    }
}

impl MediaSource for HttpRangeMediaSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        let len = self.total_len();
        if len > 0 {
            Some(len)
        } else {
            None
        }
    }
}
