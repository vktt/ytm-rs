use std::{collections::HashMap, sync::{Arc, RwLock, atomic::{AtomicBool, AtomicU16, Ordering}}};
use axum::{body::{Body, Bytes}, extract::{Path, State}, http::{header, HeaderMap, Method, Response, StatusCode}, routing::get, Router};
use futures_util::{Stream, StreamExt};
use tokio::sync::{Mutex, OnceCell, Semaphore, watch};
use crate::playback::{Media, Resolved, Resolver};

const FIRST: u64 = 64 * 1024;
const BLOCK: u64 = 256 * 1024;
const CACHE_BLOCKS: usize = 160;
const EAGER_LIMIT: u64 = 32 * 1024 * 1024;

struct Entry { video_id: String, resolved: Mutex<Resolved>, blocks: Mutex<HashMap<u64, Arc<OnceCell<Bytes>>>>, prefetch: Arc<Semaphore>, eager_started: AtomicBool, canceled: watch::Sender<bool> }
pub struct Proxy { entries: RwLock<HashMap<String, Arc<Entry>>>, resolver: Arc<Resolver>, port: AtomicU16, alive: AtomicBool, restart: Mutex<()>, #[cfg(test)] refresh: std::sync::Mutex<Option<Resolved>> }

impl Proxy {
    pub async fn start(resolver: Arc<Resolver>) -> anyhow::Result<Arc<Self>> {
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let proxy = Arc::new(Self { entries: RwLock::new(HashMap::new()), resolver, port: AtomicU16::new(port), alive: AtomicBool::new(true), restart: Mutex::new(()), #[cfg(test)] refresh: std::sync::Mutex::new(None) });
        proxy.serve(listener);
        Ok(proxy)
    }
    fn serve(self: &Arc<Self>, listener: tokio::net::TcpListener) {
        let proxy = self.clone();
        let router = Router::new().route("/stream/:name", get(serve)).route("/segment/:id/:index", get(segment)).with_state(proxy.clone());
        tokio::spawn(async move { let _ = axum::serve(listener, router).await; proxy.alive.store(false, Ordering::Release); });
    }
    pub async fn ensure_running(self: &Arc<Self>) -> anyhow::Result<()> {
        let _guard = self.restart.lock().await;
        if !self.alive.load(Ordering::Acquire) {
            let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
            self.port.store(listener.local_addr()?.port(), Ordering::Release);
            self.alive.store(true, Ordering::Release);
            self.serve(listener);
        }
        Ok(())
    }
    pub fn register(&self, video_id: String, resolved: Resolved) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let extension = match resolved.media { Media::File { .. } => "m4a", Media::Hls { .. } => "m3u8" };
        self.entries.write().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), Arc::new(Entry { video_id, resolved: Mutex::new(resolved), blocks: Mutex::new(HashMap::new()), prefetch: Arc::new(Semaphore::new(3)), eager_started: AtomicBool::new(false), canceled: watch::channel(false).0 }));
        format!("http://127.0.0.1:{}/stream/{id}.{extension}", self.port.load(Ordering::Acquire))
    }
    pub fn release(&self, url: &str) {
        if let Ok(url) = reqwest::Url::parse(url)
            && url.host_str() == Some("127.0.0.1")
            && let Some(name) = url.path().strip_prefix("/stream/")
            && let Some((id, _)) = name.rsplit_once('.')
            && let Some(entry) = self.entries.write().unwrap_or_else(|e| e.into_inner()).remove(id) { entry.canceled.send_replace(true); }
    }
    fn find(&self, id: &str) -> Option<Arc<Entry>> { self.entries.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned() }
}

fn status(s: StatusCode) -> Response<Body> { Response::builder().status(s).body(Body::empty()).unwrap() }

async fn serve(State(proxy): State<Arc<Proxy>>, Path(name): Path<String>, method: Method, headers: HeaderMap) -> Response<Body> {
    let Some((id, extension)) = name.rsplit_once('.') else { return status(StatusCode::NOT_FOUND) };
    let Some(entry) = proxy.find(id) else { return status(StatusCode::NOT_FOUND) };
    let resolved = entry.resolved.lock().await.clone();
    match &resolved.media {
        Media::File { size, .. } if extension == "m4a" => {
            let bounds = match headers.get(header::RANGE) {
                None => None,
                Some(range) => match range.to_str().ok().and_then(|r| byte_ranges(r, *size)) {
                    Some(bounds) => Some(bounds),
                    None => return Response::builder().status(StatusCode::RANGE_NOT_SATISFIABLE).header(header::CONTENT_RANGE, format!("bytes */{size}")).body(Body::empty()).unwrap(),
                },
            };
            if let Some(ranges) = bounds.as_ref().filter(|v| v.len() > 1) {
                let boundary = format!("ytm-{id}");
                let mut length = 0u64;
                let mut parts = Vec::new();
                for &(start, end) in ranges {
                    let prefix = format!("--{boundary}\r\nContent-Type: audio/mp4\r\nContent-Range: bytes {start}-{end}/{size}\r\n\r\n");
                    length += prefix.len() as u64 + end - start + 1 + 2;
                    parts.push((prefix, start, end));
                }
                let tail = format!("--{boundary}--\r\n");
                length += tail.len() as u64;
                let out = Response::builder().status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_TYPE, format!("multipart/byteranges; boundary={boundary}")).header(header::ACCEPT_RANGES, "bytes").header(header::CONTENT_LENGTH, length);
                if method == Method::HEAD { return out.body(Body::empty()).unwrap(); }
                let first = match cached_block(proxy.clone(), entry.clone(), block_of(parts[0].1), *size).await { Ok(data) => data, Err(code) => return status(code) };
                start_eager_prefetch(proxy.clone(), entry.clone(), *size);
                let mut streams = Vec::new();
                let mut first = Some(first);
                for (prefix, start, end) in parts {
                    streams.push(futures_util::stream::once(async move { Ok::<_, std::io::Error>(Bytes::from(prefix)) }).boxed());
                    streams.push(range_stream(proxy.clone(), entry.clone(), start, end, *size, first.take()).boxed());
                    streams.push(futures_util::stream::once(async { Ok::<_, std::io::Error>(Bytes::from_static(b"\r\n")) }).boxed());
                }
                streams.push(futures_util::stream::once(async move { Ok::<_, std::io::Error>(Bytes::from(tail)) }).boxed());
                return out.body(Body::from_stream(futures_util::stream::iter(streams).flatten())).unwrap();
            }
            let bound = bounds.as_ref().and_then(|v| v.first().copied());
            if method == Method::HEAD {
                let mut out = Response::builder().header(header::CONTENT_TYPE, "audio/mp4").header(header::ACCEPT_RANGES, "bytes");
                out = if let Some((start, end)) = bound { out.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}")).header(header::CONTENT_LENGTH, end - start + 1) } else { out.status(StatusCode::OK).header(header::CONTENT_LENGTH, *size) };
                return out.body(Body::empty()).unwrap();
            }
            let Some((start, end)) = bound.or_else(|| (*size > 0).then_some((0, size.saturating_sub(1)))) else { return Response::builder().status(StatusCode::OK).header(header::CONTENT_LENGTH, 0).body(Body::empty()).unwrap() };
            let first = match cached_block(proxy.clone(), entry.clone(), block_of(start), *size).await {
                Ok(data) => data,
                Err(code) => return status(code),
            };
            start_eager_prefetch(proxy.clone(), entry.clone(), *size);
            let mut out = Response::builder().header(header::CONTENT_TYPE, "audio/mp4").header(header::ACCEPT_RANGES, "bytes").header(header::CONTENT_LENGTH, end - start + 1);
            out = if bound.is_some() { out.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}")) } else { out.status(StatusCode::OK) };
            out.body(Body::from_stream(range_stream(proxy, entry, start, end, *size, Some(first)))).unwrap()
        }
        Media::Hls { segments } if extension == "m3u8" => {
            let mut list = String::from("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MEDIA-SEQUENCE:0\n");
            let end = resolved.duration_ms as f64 / 1000.0;
            let durations: Vec<f64> = segments.iter().enumerate().map(|(i, (at, _))| (segments.get(i + 1).map(|s| s.0).unwrap_or(end) - at).max(0.001)).collect();
            let target = durations.iter().copied().fold(1.0_f64, f64::max).ceil() as u64;
            list.push_str(&format!("#EXT-X-TARGETDURATION:{target}\n"));
            for (i, duration) in durations.iter().enumerate() { list.push_str(&format!("#EXTINF:{duration:.3},\nhttp://127.0.0.1:{}/segment/{id}/{i}\n", proxy.port.load(Ordering::Acquire))); }
            list.push_str("#EXT-X-ENDLIST\n");
            Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl").header(header::CONTENT_LENGTH, list.len()).body(if method == Method::HEAD { Body::empty() } else { Body::from(list) }).unwrap()
        }
        _ => status(StatusCode::NOT_FOUND),
    }
}

fn block_start(index: u64) -> u64 { if index == 0 { 0 } else { FIRST + (index - 1) * BLOCK } }
fn block_of(pos: u64) -> u64 { if pos < FIRST { 0 } else { 1 + (pos - FIRST) / BLOCK } }

fn start_eager_prefetch(proxy: Arc<Proxy>, entry: Arc<Entry>, size: u64) {
    if size > EAGER_LIMIT || size == 0 || entry.eager_started.swap(true, Ordering::AcqRel) { return; }
    let mut canceled = entry.canceled.subscribe();
    tokio::spawn(async move {
        if *canceled.borrow() { return; }
        let blocks = 0..=block_of(size - 1);
        let work = futures_util::stream::iter(blocks).for_each_concurrent(4, |index| {
            let (proxy, entry) = (proxy.clone(), entry.clone());
            async move { let _ = cached_block(proxy, entry, index, size).await; }
        });
        tokio::select! { _ = work => {}, _ = canceled.changed() => {} }
    });
}

fn byte_ranges(s: &str, size: u64) -> Option<Vec<(u64, u64)>> {
    let items: Vec<_> = s.strip_prefix("bytes=")?.split(',').collect();
    if items.len() > 16 { return None; }
    let mut ranges = Vec::new();
    for item in items {
        let range = format!("bytes={}", item.trim());
        if !valid_range(&range) { return None; }
        if let Some(bounds) = byte_range(&range, size) { ranges.push(bounds); }
    }
    (!ranges.is_empty()).then_some(ranges)
}

fn range_stream(proxy: Arc<Proxy>, entry: Arc<Entry>, start: u64, end: u64, size: u64, first: Option<Bytes>) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    futures_util::stream::unfold((proxy, entry, start, end, size, first), |(proxy, entry, pos, end, size, first)| async move {
        if pos > end { return None; }
        let idx = block_of(pos);
        let block = match first { Some(data) => Ok(data), None => cached_block(proxy.clone(), entry.clone(), idx, size).await };
        match block {
            Ok(data) => {
                for next in (idx + 1)..=(idx + 3) {
                    if size <= EAGER_LIMIT || *entry.canceled.borrow() { break; }
                    if block_start(next) >= size { break; }
                    let Ok(permit) = entry.prefetch.clone().try_acquire_owned() else { break };
                    let (proxy, entry) = (proxy.clone(), entry.clone());
                    tokio::spawn(async move {
                        let _permit = permit;
                        let mut canceled = entry.canceled.subscribe();
                        if *canceled.borrow() { return; }
                        tokio::select! { _ = cached_block(proxy, entry, next, size) => {}, _ = canceled.changed() => {} }
                    });
                }
                let offset = (pos - block_start(idx)) as usize;
                let len = (end - pos + 1).min((data.len() - offset) as u64) as usize;
                Some((Ok(data.slice(offset..offset + len)), (proxy, entry, pos + len as u64, end, size, None)))
            }
            Err(code) => Some((Err(std::io::Error::other(format!("upstream stream failed: {code}"))), (proxy, entry, end + 1, end, size, None))),
        }
    })
}

async fn cached_block(proxy: Arc<Proxy>, entry: Arc<Entry>, index: u64, size: u64) -> Result<Bytes, StatusCode> {
    let slot = {
        let mut blocks = entry.blocks.lock().await;
        if blocks.len() >= CACHE_BLOCKS && !blocks.contains_key(&index) {
            // Never remove a block while a request is filling or using it.
            if let Some(old) = blocks.iter().find(|(_, value)| Arc::strong_count(value) == 1 && value.get().is_some()).map(|(&key, _)| key) { blocks.remove(&old); }
        }
        blocks.entry(index).or_insert_with(|| Arc::new(OnceCell::new())).clone()
    };
    let value = slot.get_or_try_init(|| async {
        let start = block_start(index);
        let end = block_start(index + 1).min(size) - 1;
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, format!("bytes={start}-{end}").parse().unwrap());
        let response = forward(&proxy, &entry, None, &headers).await;
        if response.status() != StatusCode::PARTIAL_CONTENT { return Err(response.status()); }
        let data = tokio::time::timeout(std::time::Duration::from_secs(30), axum::body::to_bytes(response.into_body(), (end - start + 1) as usize)).await.map_err(|_| StatusCode::GATEWAY_TIMEOUT)?.map_err(|_| StatusCode::BAD_GATEWAY)?;
        if data.len() as u64 != end - start + 1 { return Err(StatusCode::BAD_GATEWAY); }
        let data = if index == 0 { patch_fmp4_duration(data) } else { data };
        Ok(data)
    }).await?;
    Ok(value.clone())
}

/// YouTube's adaptive AAC streams are DASH fragmented MP4s that write the full duration
/// into `moov` (`mvhd`/`tkhd`/`mdhd`) in addition to the `moof` fragments. Apple's
/// `AVPlayer` sums both, doubling the reported duration and breaking seeks past the real
/// end. Per ISO 14496-12, fragmented MP4s (`mvex` present) must set those header
/// durations to 0; zeroing them in-place preserves exact byte length and offsets.
fn patch_fmp4_duration(data: Bytes) -> Bytes {
    fn boxes(buf: &[u8], start: usize, end: usize) -> impl Iterator<Item = ([u8; 4], usize, usize)> + '_ {
        let mut cursor = start;
        std::iter::from_fn(move || {
            if cursor + 8 > end { return None; }
            let size = u32::from_be_bytes(buf[cursor..cursor + 4].try_into().ok()?) as usize;
            if size < 8 || cursor + size > end { return None; }
            let kind: [u8; 4] = buf[cursor + 4..cursor + 8].try_into().ok()?;
            let body = cursor + 8;
            let next = cursor + size;
            cursor = next;
            Some((kind, body, next))
        })
    }
    let Some((_, moov_body, moov_end)) = boxes(&data, 0, data.len()).find(|(k, _, _)| k == b"moov") else { return data };
    if !boxes(&data, moov_body, moov_end).any(|(k, _, _)| &k == b"mvex") { return data; }
    let mut edits: Vec<(usize, usize)> = Vec::new();
    let mut record = |body: usize, end: usize, v0: usize, v1: usize| {
        if body >= end { return; }
        match data[body] {
            0 if body + v0 + 4 <= end => edits.push((body + v0, 4)),
            1 if body + v1 + 8 <= end => edits.push((body + v1, 8)),
            _ => {}
        }
    };
    for (kind, body, end) in boxes(&data, moov_body, moov_end) {
        if &kind == b"mvhd" { record(body, end, 16, 24); }
        else if &kind == b"trak" {
            for (tk, tb, te) in boxes(&data, body, end) {
                if &tk == b"tkhd" { record(tb, te, 20, 28); }
                else if &tk == b"mdia" {
                    for (mk, mb, me) in boxes(&data, tb, te) {
                        if &mk == b"mdhd" { record(mb, me, 16, 24); }
                    }
                }
            }
        }
    }
    if edits.is_empty() { return data; }
    let mut out = data.to_vec();
    for (offset, len) in edits { out[offset..offset + len].fill(0); }
    Bytes::from(out)
}

async fn segment(State(proxy): State<Arc<Proxy>>, Path((id, index)): Path<(String, usize)>, method: Method, headers: HeaderMap) -> Response<Body> {
    let Some(entry) = proxy.find(&id) else { return status(StatusCode::NOT_FOUND) };
    if method == Method::HEAD { return forward_method(&proxy, &entry, Some(index), &headers, Method::HEAD).await; }
    forward(&proxy, &entry, Some(index), &headers).await
}

async fn forward(proxy: &Proxy, entry: &Entry, segment: Option<usize>, headers: &HeaderMap) -> Response<Body> {
    forward_method(proxy, entry, segment, headers, Method::GET).await
}

async fn forward_method(proxy: &Proxy, entry: &Entry, segment: Option<usize>, headers: &HeaderMap, method: Method) -> Response<Body> {
    let range = match headers.get(header::RANGE) { Some(v) => match v.to_str() { Ok(v) if valid_range(v) => Some(v), _ => return status(StatusCode::RANGE_NOT_SATISFIABLE) }, None => None };
    let old = entry.resolved.lock().await.clone();
    let google_range = match (&old.media, range) {
        (Media::File { url, size }, Some(range)) if is_googlevideo(url) => byte_range(range, *size).map(|(start, end)| (start, end, *size)),
        _ => None,
    };
    let request = |r: &Resolved| -> Option<reqwest::RequestBuilder> {
        let url = match (&r.media, segment) { (Media::File { url, .. }, None) => url, (Media::Hls { segments }, Some(i)) => &segments.get(i)?.1, _ => return None };
        let target = match google_range { Some((start, end, _)) => format!("{url}{}range={start}-{end}", if url.contains('?') { "&" } else { "?" }), None => url.to_owned() };
        let mut req = proxy.resolver.http.request(method.clone(), target).timeout(std::time::Duration::from_secs(30)).header(header::USER_AGENT, r.ua).header(header::ACCEPT_ENCODING, "identity");
        if google_range.is_none() && let Some(range) = range { req = req.header(header::RANGE, range); }
        Some(req)
    };
    let Some(req) = request(&old) else { return status(StatusCode::NOT_FOUND) };
    let mut response = match req.send().await { Ok(r) => r, Err(_) => return status(StatusCode::BAD_GATEWAY) };
    if response.status() == StatusCode::FORBIDDEN {
        let mut current = entry.resolved.lock().await;
        // Reuse a refresh made by another concurrent request.
        let same = match (&current.media, &old.media) { (Media::File { url: a, .. }, Media::File { url: b, .. }) => a == b, (Media::Hls { segments: a }, Media::Hls { segments: b }) => a == b, _ => false };
        if same {
            #[cfg(test)]
            let test_refresh = proxy.refresh.lock().unwrap().take();
            #[cfg(not(test))]
            let test_refresh: Option<Resolved> = None;
            let new = match test_refresh { Some(new) => new, None => match proxy.resolver.resolve_from(old.source, &entry.video_id).await { Ok(new) => new, Err(_) => return status(StatusCode::BAD_GATEWAY) } };
            if !compatible(&old, &new) { return status(StatusCode::BAD_GATEWAY); }
            *current = new;
        }
        let Some(req) = request(&current) else { return status(StatusCode::BAD_GATEWAY) };
        drop(current);
        response = match req.send().await { Ok(r) => r, Err(_) => return status(StatusCode::BAD_GATEWAY) };
    }
    let code = response.status();
    if let Some((start, end, size)) = google_range && code == StatusCode::OK {
        let length = response.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
        if length != Some(end - start + 1) { return status(StatusCode::BAD_GATEWAY); }
        return Response::builder().status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_TYPE, "audio/mp4").header(header::ACCEPT_RANGES, "bytes").header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}")).header(header::CONTENT_LENGTH, end - start + 1).body(Body::from_stream(response.bytes_stream())).unwrap();
    }
    if range.is_some() && code == StatusCode::OK { return status(StatusCode::BAD_GATEWAY); }
    if code == StatusCode::PARTIAL_CONTENT && (response.headers().get(header::CONTENT_RANGE).is_none() || response.headers().get(header::CONTENT_LENGTH).is_none()) { return status(StatusCode::BAD_GATEWAY); }
    if let (Media::File { size, .. }, Some(range), StatusCode::PARTIAL_CONTENT) = (&old.media, range, code) {
        let Some((start, end)) = byte_range(range, *size) else { return status(StatusCode::RANGE_NOT_SATISFIABLE) };
        let expected = format!("bytes {start}-{end}/{size}");
        let actual = response.headers().get(header::CONTENT_RANGE).and_then(|v| v.to_str().ok());
        let length = response.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
        if actual != Some(expected.as_str()) || length != Some(end - start + 1) { return status(StatusCode::BAD_GATEWAY); }
    }
    let mut out = Response::builder().status(code);
    for key in [header::CONTENT_RANGE, header::CONTENT_LENGTH] { if let Some(value) = response.headers().get(&key) { out = out.header(key, value); } }
    if segment.is_none() { out = out.header(header::CONTENT_TYPE, "audio/mp4").header(header::ACCEPT_RANGES, "bytes"); }
    else if let Some(content_type) = response.headers().get(header::CONTENT_TYPE) { out = out.header(header::CONTENT_TYPE, content_type); }
    out.body(if method == Method::HEAD { Body::empty() } else { Body::from_stream(response.bytes_stream()) }).unwrap_or_else(|_| status(StatusCode::BAD_GATEWAY))
}

fn is_googlevideo(url: &str) -> bool {
    reqwest::Url::parse(url).ok().and_then(|url| url.host_str().map(|host| host == "googlevideo.com" || host.ends_with(".googlevideo.com"))).unwrap_or(false)
}

fn valid_range(s: &str) -> bool {
    let Some((a, b)) = s.strip_prefix("bytes=").and_then(|s| s.split_once('-')) else { return false };
    if a.is_empty() { return b.parse::<u64>().is_ok_and(|n| n > 0); }
    let Ok(start) = a.parse::<u64>() else { return false };
    b.is_empty() || b.parse::<u64>().is_ok_and(|end| end >= start)
}

fn byte_range(s: &str, size: u64) -> Option<(u64, u64)> {
    if !valid_range(s) || size == 0 { return None; }
    let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
    if a.is_empty() { let suffix = b.parse::<u64>().ok()?; return Some((size.saturating_sub(suffix), size - 1)); }
    let start = a.parse::<u64>().ok()?;
    if start >= size { return None; }
    let end = if b.is_empty() { size - 1 } else { b.parse::<u64>().ok()?.min(size - 1) };
    Some((start, end))
}

fn compatible(a: &Resolved, b: &Resolved) -> bool {
    match (&a.media, &b.media) {
        (Media::File { size: a, .. }, Media::File { size: b, .. }) => a == b,
        (Media::Hls { segments: a }, Media::Hls { segments: b }) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() < 0.001),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::Source;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const DATA: &[u8] = b"0123456789";

    async fn upstream(Path(path): Path<String>, State(count): State<Arc<AtomicUsize>>, method: Method, uri: axum::extract::OriginalUri, headers: HeaderMap) -> Response<Body> {
        count.fetch_add(1, Ordering::SeqCst);
        assert_eq!(headers.get(header::USER_AGENT).unwrap(), "test-agent");
        if path == "expired" { return status(StatusCode::FORBIDDEN); }
        if path == "ignore" { return Response::builder().status(200).header(header::CONTENT_LENGTH, DATA.len()).body(Body::from(DATA)).unwrap(); }
        if let Some(range) = uri.0.query().and_then(|q| q.strip_prefix("range=")) {
            let (start, end) = byte_range(&format!("bytes={range}"), DATA.len() as u64).unwrap();
            let data = &DATA[start as usize..=end as usize];
            return Response::builder().status(200).header(header::CONTENT_LENGTH, data.len()).body(Body::from(data)).unwrap();
        }
        if let Some(range) = headers.get(header::RANGE) {
            let Some((start, end)) = byte_range(range.to_str().unwrap(), DATA.len() as u64) else { return status(StatusCode::RANGE_NOT_SATISFIABLE) };
            let data = &DATA[start as usize..=end as usize];
            return Response::builder().status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{}", DATA.len())).header(header::CONTENT_LENGTH, data.len()).body(if method == Method::HEAD { Body::empty() } else { Body::from(data) }).unwrap();
        }
        Response::builder().status(200).header(header::CONTENT_LENGTH, DATA.len()).body(if method == Method::HEAD { Body::empty() } else { Body::from(DATA) }).unwrap()
    }

    async fn setup() -> (Arc<Proxy>, String, Arc<AtomicUsize>, reqwest::Client) {
        let count = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let router = Router::new().route("/:path", get(upstream)).with_state(count.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let dir = std::env::current_dir().unwrap().join("target").join(format!("proxy-test-{}", uuid::Uuid::new_v4()));
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let resolver = Arc::new(Resolver { api: Arc::new(ytm_rs::ytmapi::Api::new(&dir)), http: http.clone(), solver: ytm_rs::jsc::Solver::new(&dir) });
        let proxy = Proxy::start(resolver).await.unwrap();
        (proxy, format!("http://127.0.0.1:{port}"), count, http)
    }

    fn file(url: String) -> Resolved {
        Resolved { source: Source::Vision, media: Media::File { url, size: DATA.len() as u64 }, duration_ms: 10000, loudness_db: None, ua: "test-agent" }
    }

    #[tokio::test]
    async fn proxy_serves_ranges_heads_and_rejects_bad_ranges() {
        let (proxy, upstream, _, client) = setup().await;
        let url = proxy.register("song".into(), file(format!("{upstream}/file")));
        let head = client.head(&url).send().await.unwrap();
        assert_eq!(head.status(), 200);
        assert_eq!(head.headers()[header::CONTENT_LENGTH], "10");
        assert_eq!(head.headers()[header::ACCEPT_RANGES], "bytes");
        let head = client.head(&url).header(header::RANGE, "bytes=2-5").send().await.unwrap();
        assert_eq!(head.status(), 206);
        assert_eq!(head.headers()[header::CONTENT_RANGE], "bytes 2-5/10");
        assert_eq!(head.headers()[header::CONTENT_LENGTH], "4");
        for (range, content_range, body) in [("bytes=2-5", "bytes 2-5/10", "2345"), ("bytes=8-", "bytes 8-9/10", "89"), ("bytes=-3", "bytes 7-9/10", "789")] {
            let response = client.get(&url).header(header::RANGE, range).send().await.unwrap();
            assert_eq!(response.status(), 206);
            assert_eq!(response.headers()[header::CONTENT_RANGE], content_range);
            assert_eq!(response.headers()[header::CONTENT_TYPE], "audio/mp4");
            assert_eq!(response.text().await.unwrap(), body);
        }
        assert_eq!(client.get(&url).send().await.unwrap().text().await.unwrap(), "0123456789");
        let bad = client.get(&url).header(header::RANGE, "bytes=20-").send().await.unwrap();
        assert_eq!(bad.status(), 416);
        assert_eq!(bad.headers()[header::CONTENT_RANGE], "bytes */10");
        let multi = client.get(&url).header(header::RANGE, "bytes=0-1,4-5").send().await.unwrap();
        assert_eq!(multi.status(), 206);
        let content_type = multi.headers()[header::CONTENT_TYPE].to_str().unwrap().to_owned();
        let boundary = content_type.strip_prefix("multipart/byteranges; boundary=").unwrap();
        let length: usize = multi.headers()[header::CONTENT_LENGTH].to_str().unwrap().parse().unwrap();
        let body = multi.text().await.unwrap();
        assert_eq!(body.len(), length);
        assert_eq!(body, format!("--{boundary}\r\nContent-Type: audio/mp4\r\nContent-Range: bytes 0-1/10\r\n\r\n01\r\n--{boundary}\r\nContent-Type: audio/mp4\r\nContent-Range: bytes 4-5/10\r\n\r\n45\r\n--{boundary}--\r\n"));
        let head = client.head(&url).header(header::RANGE, "bytes=0-1,4-5").send().await.unwrap();
        assert_eq!(head.status(), 206);
        assert_eq!(head.headers()[header::CONTENT_LENGTH].to_str().unwrap().parse::<usize>().unwrap(), length);
        let ignored = proxy.register("song".into(), file(format!("{upstream}/ignore")));
        assert_eq!(client.get(ignored).header(header::RANGE, "bytes=0-1").send().await.unwrap().status(), 502);
    }

    #[tokio::test]
    async fn proxy_refreshes_an_expired_url_once_and_preserves_range() {
        let (proxy, upstream, count, client) = setup().await;
        *proxy.refresh.lock().unwrap() = Some(file(format!("{upstream}/file")));
        let url = proxy.register("song".into(), file(format!("{upstream}/expired")));
        let response = client.get(url).header(header::RANGE, "bytes=2-5").send().await.unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.text().await.unwrap(), "2345");
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn concurrent_probes_share_one_refresh_and_one_cached_block() {
        let (proxy, upstream, count, client) = setup().await;
        *proxy.refresh.lock().unwrap() = Some(file(format!("{upstream}/file")));
        let url = proxy.register("song".into(), file(format!("{upstream}/expired")));
        let requests = (0..12).map(|_| {
            let (client, url) = (client.clone(), url.clone());
            async move {
                let response = client.get(url).header(header::RANGE, "bytes=2-5").send().await.unwrap();
                assert_eq!(response.status(), 206);
                assert_eq!(response.text().await.unwrap(), "2345");
            }
        });
        futures_util::future::join_all(requests).await;
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn persistent_connection_accepts_multiple_range_heads() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (proxy, upstream, _, _) = setup().await;
        let url = proxy.register("song".into(), file(format!("{upstream}/file")));
        let url = reqwest::Url::parse(&url).unwrap();
        let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", url.port().unwrap())).await.unwrap();
        let request = format!("HEAD {} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=2-5\r\n\r\nHEAD {} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=8-\r\nConnection: close\r\n\r\n", url.path(), url.path());
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        socket.read_to_end(&mut response).await.unwrap();
        let response = String::from_utf8(response).unwrap().to_ascii_lowercase();
        assert_eq!(response.matches("http/1.1 206 partial content").count(), 2);
        assert!(response.contains("content-range: bytes 2-5/10"));
        assert!(response.contains("content-range: bytes 8-9/10"));
        assert!(response.contains("content-length: 4"));
        assert!(response.contains("content-length: 2"));
    }

    #[tokio::test]
    async fn disconnected_client_does_not_break_later_requests() {
        use tokio::io::AsyncWriteExt;
        let (proxy, upstream, _, client) = setup().await;
        let url = proxy.register("song".into(), file(format!("{upstream}/file")));
        let parsed = reqwest::Url::parse(&url).unwrap();
        let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", parsed.port().unwrap())).await.unwrap();
        socket.write_all(format!("GET {} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=0-9\r\n\r\n", parsed.path()).as_bytes()).await.unwrap();
        drop(socket);
        let response = client.get(url).header(header::RANGE, "bytes=1-3").send().await.unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.text().await.unwrap(), "123");
    }

    #[tokio::test]
    async fn refresh_does_not_change_file_length_or_retry_twice() {
        let (proxy, upstream, count, client) = setup().await;
        let mut changed = file(format!("{upstream}/file"));
        changed.media = Media::File { url: format!("{upstream}/file"), size: 11 };
        *proxy.refresh.lock().unwrap() = Some(changed);
        let url = proxy.register("song".into(), file(format!("{upstream}/expired")));
        assert_eq!(client.get(&url).header(header::RANGE, "bytes=0-1").send().await.unwrap().status(), 502);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        *proxy.refresh.lock().unwrap() = Some(file(format!("{upstream}/expired")));
        assert_eq!(client.get(&url).header(header::RANGE, "bytes=0-1").send().await.unwrap().status(), 403);
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn googlevideo_parameter_ranges_are_exposed_as_http_partial_content() {
        let (original, upstream, _, client) = setup().await;
        let addr = reqwest::Url::parse(&upstream).unwrap().socket_addrs(|| None).unwrap()[0];
        let http = reqwest::Client::builder().no_proxy().resolve("test.googlevideo.com", addr).build().unwrap();
        let dir = std::env::current_dir().unwrap().join("target");
        let resolver = Arc::new(Resolver { api: original.resolver.api.clone(), http, solver: ytm_rs::jsc::Solver::new(&dir) });
        let proxy = Proxy::start(resolver).await.unwrap();
        let url = proxy.register("song".into(), file(format!("http://test.googlevideo.com:{}/file", addr.port())));
        let response = client.get(url).header(header::RANGE, "bytes=2-5").send().await.unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 2-5/10");
        assert_eq!(response.text().await.unwrap(), "2345");
    }

    #[tokio::test]
    async fn hls_playlist_points_only_to_local_segments() {
        let (proxy, upstream, _, client) = setup().await;
        let resolved = Resolved { source: Source::Hls, media: Media::Hls { segments: vec![(0.0, format!("{upstream}/file")), (5.0, format!("{upstream}/file"))] }, duration_ms: 10000, loudness_db: None, ua: "test-agent" };
        let url = proxy.register("song".into(), resolved);
        let playlist = client.get(url).send().await.unwrap().text().await.unwrap();
        assert!(playlist.contains("#EXT-X-TARGETDURATION:5"));
        assert!(!playlist.contains(&upstream));
        let segment = playlist.lines().find(|line| line.starts_with("http://")).unwrap();
        assert_eq!(client.get(segment).send().await.unwrap().text().await.unwrap(), "0123456789");
    }

    #[tokio::test]
    async fn concurrent_out_of_order_seeks_share_cached_blocks_and_prefetch() {
        const SIZE: u64 = 4 * 1024 * 1024;
        let count = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = (count.clone(), active.clone(), peak.clone());
        let router = Router::new().route("/file", get(|State((count, active, peak)): State<(Arc<AtomicUsize>, Arc<AtomicUsize>, Arc<AtomicUsize>)>, headers: HeaderMap| async move {
            count.fetch_add(1, Ordering::SeqCst);
            let n = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(n, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            active.fetch_sub(1, Ordering::SeqCst);
            let (start, end) = byte_range(headers[header::RANGE].to_str().unwrap(), SIZE).unwrap();
            let data: Vec<u8> = (start..=end).map(|p| (p % 251) as u8).collect();
            Response::builder().status(206).header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{SIZE}")).header(header::CONTENT_LENGTH, data.len()).body(Body::from(data)).unwrap()
        })).with_state(state);
        tokio::spawn(async move { let _ = axum::serve(listener, router).await; });
        let (proxy, _, _, client) = setup().await;
        let mut resolved = file(format!("http://127.0.0.1:{port}/file"));
        resolved.media = Media::File { url: format!("http://127.0.0.1:{port}/file"), size: SIZE };
        let url = proxy.register("song".into(), resolved);
        let positions = [3_100_000, 100_000, 3_100_100, 1_500_000, 100_100];
        let requests = positions.into_iter().map(|pos| {
            let (client, url) = (client.clone(), url.clone());
            async move {
                let response = client.get(url).header(header::RANGE, format!("bytes={pos}-{}", pos + 63)).send().await.unwrap();
                assert_eq!(response.status(), 206);
                assert_eq!(response.headers()[header::CONTENT_RANGE], format!("bytes {pos}-{}/{SIZE}", pos + 63));
                assert_eq!(response.bytes().await.unwrap().as_ref(), (pos..pos + 64).map(|p| (p % 251) as u8).collect::<Vec<_>>());
            }
        });
        futures_util::future::join_all(requests).await;
        assert!(peak.load(Ordering::SeqCst) > 1, "different blocks should download concurrently");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let before = count.load(Ordering::SeqCst);
        let response = client.get(&url).header(header::RANGE, "bytes=3100000-3100063").send().await.unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.bytes().await.unwrap().len(), 64);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(count.load(Ordering::SeqCst), before, "a cached seek must not fetch upstream");
        proxy.release(&url);
        assert_eq!(client.get(url).send().await.unwrap().status(), 404);
    }

    #[tokio::test]
    async fn eager_prefetch_populates_every_block_for_repeated_seeks() {
        const SIZE: u64 = FIRST + 9 * BLOCK + 100;
        let count = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let router = Router::new().route("/file", get(|State(count): State<Arc<AtomicUsize>>, headers: HeaderMap| async move {
            count.fetch_add(1, Ordering::SeqCst);
            let (start, end) = byte_range(headers[header::RANGE].to_str().unwrap(), SIZE).unwrap();
            let data = vec![(start % 251) as u8; (end - start + 1) as usize];
            Response::builder().status(206).header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{SIZE}")).header(header::CONTENT_LENGTH, data.len()).body(Body::from(data)).unwrap()
        })).with_state(count.clone());
        tokio::spawn(async move { let _ = axum::serve(listener, router).await; });
        let (proxy, _, _, client) = setup().await;
        let mut resolved = file(format!("http://127.0.0.1:{port}/file"));
        resolved.media = Media::File { url: format!("http://127.0.0.1:{port}/file"), size: SIZE };
        let url = proxy.register("song".into(), resolved);
        client.get(&url).header(header::RANGE, "bytes=0-10").send().await.unwrap().bytes().await.unwrap();
        let parsed = reqwest::Url::parse(&url).unwrap();
        let id = parsed.path().strip_prefix("/stream/").unwrap().strip_suffix(".m4a").unwrap();
        let entry = proxy.find(id).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let blocks = entry.blocks.lock().await;
                if blocks.len() == (block_of(SIZE - 1) + 1) as usize && blocks.values().all(|slot| slot.get().is_some()) { break; }
                drop(blocks);
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        }).await.unwrap();
        let before = count.load(Ordering::SeqCst);
        tokio::time::timeout(std::time::Duration::from_millis(5), async {
            for index in [9, 2, 8, 1, 0, 9] {
                let data = cached_block(proxy.clone(), entry.clone(), index, SIZE).await.unwrap();
                assert_eq!(data[0], (block_start(index) % 251) as u8);
            }
        }).await.expect("cached blocks should not wait for the network");
        assert_eq!(count.load(Ordering::SeqCst), before);
        proxy.release(&url);
    }

    #[tokio::test]
    async fn release_cancels_prefetch_and_foreground_bypasses_its_workers() {
        const SIZE: u64 = FIRST + 12 * BLOCK;
        let count = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Semaphore::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let router = Router::new().route("/file", get(|State((count, gate)): State<(Arc<AtomicUsize>, Arc<Semaphore>)>, headers: HeaderMap| async move {
            let (start, end) = byte_range(headers[header::RANGE].to_str().unwrap(), SIZE).unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            if start != 0 && start != block_start(10) { gate.acquire().await.unwrap().forget(); }
            let data = vec![0u8; (end - start + 1) as usize];
            Response::builder().status(206).header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{SIZE}")).header(header::CONTENT_LENGTH, data.len()).body(Body::from(data)).unwrap()
        })).with_state((count.clone(), gate.clone()));
        tokio::spawn(async move { let _ = axum::serve(listener, router).await; });
        let (proxy, _, _, client) = setup().await;
        let mut resolved = file(format!("http://127.0.0.1:{port}/file"));
        resolved.media = Media::File { url: format!("http://127.0.0.1:{port}/file"), size: SIZE };
        let url = proxy.register("song".into(), resolved);
        client.get(&url).header(header::RANGE, "bytes=0-1").send().await.unwrap().bytes().await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while count.load(Ordering::SeqCst) < 5 { tokio::time::sleep(std::time::Duration::from_millis(5)).await; }
        }).await.unwrap();
        let position = block_start(10);
        let response = tokio::time::timeout(std::time::Duration::from_secs(1), client.get(&url).header(header::RANGE, format!("bytes={position}-{position}")).send()).await.unwrap().unwrap();
        assert_eq!(response.bytes().await.unwrap().len(), 1);
        proxy.release(&url);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let before = count.load(Ordering::SeqCst);
        gate.add_permits(20);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(count.load(Ordering::SeqCst), before, "release must stop scheduling prefetch");
        assert_eq!(client.get(url).send().await.unwrap().status(), 404);
    }

    #[test]
    fn patch_fmp4_duration_zeroes_fragmented_headers_in_place() {
        fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out
        }
        let mut mvhd = vec![0u8; 24];
        mvhd[16..20].copy_from_slice(&9_397_248u32.to_be_bytes());
        let mut tkhd = vec![0u8; 28];
        tkhd[20..24].copy_from_slice(&9_397_248u32.to_be_bytes());
        let mut mdhd = vec![0u8; 24];
        mdhd[16..20].copy_from_slice(&9_397_248u32.to_be_bytes());
        let mdia = mp4_box(b"mdia", &mp4_box(b"mdhd", &mdhd));
        let mut trak_body = mp4_box(b"tkhd", &tkhd);
        trak_body.extend_from_slice(&mdia);
        let trak = mp4_box(b"trak", &trak_body);
        let mvex = mp4_box(b"mvex", &[0u8; 8]);
        let mut moov_body = mp4_box(b"mvhd", &mvhd);
        moov_body.extend_from_slice(&trak);
        let plain = Bytes::from([mp4_box(b"ftyp", &[0u8; 8]), mp4_box(b"moov", &moov_body)].concat());
        assert_eq!(patch_fmp4_duration(plain.clone()), plain, "non-fragmented MP4 must stay untouched");

        moov_body.extend_from_slice(&mvex);
        let fragmented = Bytes::from([mp4_box(b"ftyp", &[0u8; 8]), mp4_box(b"moov", &moov_body)].concat());
        let patched = patch_fmp4_duration(fragmented.clone());
        assert_eq!(patched.len(), fragmented.len(), "byte length must not change");
        assert_ne!(patched, fragmented);
        let target = 9_397_248u32.to_be_bytes();
        assert!(!patched.windows(4).any(|w| w == target), "all three duration fields must be zeroed");
    }
}
