use std::{collections::HashMap, sync::{Arc, RwLock}};
use axum::{body::Body, extract::{Path, State}, http::{header, HeaderMap, Method, Response, StatusCode}, routing::get, Router};
use tokio::sync::Mutex;
use crate::playback::{Media, Resolved, Resolver};

struct Entry { video_id: String, resolved: Mutex<Resolved> }
pub struct Proxy { entries: RwLock<HashMap<String, Arc<Entry>>>, resolver: Arc<Resolver>, port: u16, #[cfg(test)] refresh: std::sync::Mutex<Option<Resolved>> }

impl Proxy {
    pub async fn start(resolver: Arc<Resolver>) -> anyhow::Result<Arc<Self>> {
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let proxy = Arc::new(Self { entries: RwLock::new(HashMap::new()), resolver, port, #[cfg(test)] refresh: std::sync::Mutex::new(None) });
        let router = Router::new().route("/stream/:name", get(serve)).route("/segment/:id/:index", get(segment)).with_state(proxy.clone());
        tokio::spawn(async move { let _ = axum::serve(listener, router).await; });
        Ok(proxy)
    }
    pub fn register(&self, video_id: String, resolved: Resolved) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let extension = match resolved.media { Media::File { .. } => "m4a", Media::Hls { .. } => "m3u8" };
        self.entries.write().unwrap().insert(id.clone(), Arc::new(Entry { video_id, resolved: Mutex::new(resolved) }));
        format!("http://127.0.0.1:{}/stream/{id}.{extension}", self.port)
    }
    pub fn clear(&self) { self.entries.write().unwrap().clear(); }
    fn find(&self, id: &str) -> Option<Arc<Entry>> { self.entries.read().unwrap().get(id).cloned() }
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
                Some(range) => match range.to_str().ok().and_then(|r| byte_range(r, *size)) {
                    Some(bounds) => Some(bounds),
                    None => return Response::builder().status(StatusCode::RANGE_NOT_SATISFIABLE).header(header::CONTENT_RANGE, format!("bytes */{size}")).body(Body::empty()).unwrap(),
                },
            };
            if method == Method::HEAD {
                let mut out = Response::builder().header(header::CONTENT_TYPE, "audio/mp4").header(header::ACCEPT_RANGES, "bytes");
                out = if let Some((start, end)) = bounds { out.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}")).header(header::CONTENT_LENGTH, end - start + 1) } else { out.status(StatusCode::OK).header(header::CONTENT_LENGTH, *size) };
                return out.body(Body::empty()).unwrap();
            }
            forward(&proxy, &entry, None, &headers).await
        }
        Media::Hls { segments } if extension == "m3u8" => {
            let mut list = String::from("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MEDIA-SEQUENCE:0\n");
            let end = resolved.duration_ms as f64 / 1000.0;
            let durations: Vec<f64> = segments.iter().enumerate().map(|(i, (at, _))| (segments.get(i + 1).map(|s| s.0).unwrap_or(end) - at).max(0.001)).collect();
            let target = durations.iter().copied().fold(1.0_f64, f64::max).ceil() as u64;
            list.push_str(&format!("#EXT-X-TARGETDURATION:{target}\n"));
            for (i, duration) in durations.iter().enumerate() { list.push_str(&format!("#EXTINF:{duration:.3},\nhttp://127.0.0.1:{}/segment/{id}/{i}\n", proxy.port)); }
            list.push_str("#EXT-X-ENDLIST\n");
            Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl").header(header::CONTENT_LENGTH, list.len()).body(if method == Method::HEAD { Body::empty() } else { Body::from(list) }).unwrap()
        }
        _ => status(StatusCode::NOT_FOUND),
    }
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
        let mut req = proxy.resolver.http.request(method.clone(), target).header(header::USER_AGENT, r.ua).header(header::ACCEPT_ENCODING, "identity");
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
        assert_eq!(client.get(&url).header(header::RANGE, "bytes=0-1,4-5").send().await.unwrap().status(), 416);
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
}
