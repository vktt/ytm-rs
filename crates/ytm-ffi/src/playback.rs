use std::sync::Arc;
use ytm_rs::{innertube::{self, Want}, jsc, webmusic, ytmapi::Api};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source { Vision, Producer, Web, Hls }

#[derive(Clone)]
pub enum Media { File { url: String, size: u64 }, Hls { segments: Vec<(f64, String)> } }

#[derive(Clone)]
pub struct Resolved { pub source: Source, pub media: Media, pub duration_ms: u64, pub loudness_db: Option<f32>, pub ua: &'static str }

pub struct Resolver { pub api: Arc<Api>, pub http: reqwest::Client, pub solver: jsc::Solver }

impl Resolver {
    pub async fn resolve_download(&self, id: &str) -> anyhow::Result<Resolved> {
        // HLS is not a progressive AAC file and cannot be saved as an m4a.
        let first = match self.resolve_from(Source::Vision, id).await { Ok(s) => return Ok(s), Err(e) => e };
        if let Ok(s) = self.resolve_from(Source::Web, id).await { return Ok(s); }
        if let Ok(s) = self.resolve_from(Source::Producer, id).await { return Ok(s); }
        Err(first)
    }
    pub async fn resolve_from(&self, source: Source, id: &str) -> anyhow::Result<Resolved> {
        let file = |s: innertube::Stream, ua| Resolved { source, media: Media::File { url: s.url, size: s.size }, duration_ms: s.duration_ms, loudness_db: s.loudness_db, ua };
        match source {
            Source::Vision => {
                let visitor = self.api.visitor_data(false).await?;
                Ok(file(innertube::audio_stream(&self.http, id, &visitor, Want::Aac).await?, innertube::UA))
            }
            Source::Producer => {
                let visitor = self.api.visitor_data(false).await?;
                Ok(file(innertube::ios_producer_audio_stream(&self.http, id, &visitor).await?, innertube::IOS_PRODUCER_UA))
            }
            Source::Web => {
                let session = self.api.account().ok_or_else(|| anyhow::anyhow!("signed out"))?;
                let result = session.audio_stream(&self.http, &self.solver, id, Want::Aac).await;
                let replaced = session.take_replaced();
                self.api.keep(&session, replaced.iter().map(String::as_str));
                match result? {
                    webmusic::Audio::YouTube(s) => Ok(file(s, webmusic::UA)),
                    webmusic::Audio::Feed(_) => anyhow::bail!("RSS podcast streams are not supported"),
                }
            }
            Source::Hls => {
                let visitor = self.api.visitor_data(false).await?;
                let s = innertube::hls_audio(&self.http, id, &visitor).await?;
                Ok(Resolved { source, media: Media::Hls { segments: s.segments }, duration_ms: s.duration_ms, loudness_db: s.loudness_db, ua: innertube::UA })
            }
        }
    }

    pub async fn resolve(&self, id: &str) -> anyhow::Result<Resolved> {
        // The signed-in web player's files need a PO token unless the account is Premium.
        if let Some(session) = self.api.account() {
            let premium = session.is_premium(&self.http).await.unwrap_or(false);
            let replaced = session.take_replaced();
            self.api.keep(&session, replaced.iter().map(String::as_str));
            if premium && let Ok(s) = self.resolve_from(Source::Web, id).await { return Ok(s); }
        }
        let first = match self.resolve_from(Source::Vision, id).await { Ok(s) => return Ok(s), Err(e) => e };
        if let Ok(s) = self.resolve_from(Source::Hls, id).await { return Ok(s); }
        if let Ok(s) = self.resolve_from(Source::Producer, id).await { return Ok(s); }
        Err(first)
    }
}
