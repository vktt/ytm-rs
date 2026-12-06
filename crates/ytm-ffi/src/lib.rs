//! Swift-facing bridge to the portable ytm-rs core.
mod playback;
mod proxy;
mod types;
pub use types::*;

use std::{path::PathBuf, sync::Arc};
use playback::{Media, Resolver};
use ytm_rs::{lyrics, model, ytm, ytmapi::Api};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum YtmError {
    #[error("{message}")]
    Failure { message: String },
}
impl From<anyhow::Error> for YtmError { fn from(e: anyhow::Error) -> Self { Self::Failure { message: format!("{e:#}") } } }

#[derive(uniffi::Object)]
pub struct YtmCore {
    runtime: tokio::runtime::Runtime,
    api: Arc<Api>,
    proxy: Arc<proxy::Proxy>,
    resolver: Arc<Resolver>,
    lyrics: lyrics::Client,
}

#[uniffi::export]
impl YtmCore {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, YtmError> {
        fn create(data_dir: String) -> anyhow::Result<Arc<YtmCore>> {
            anyhow::ensure!(!data_dir.trim().is_empty(), "data directory is empty");
            let dir = PathBuf::from(data_dir);
            std::fs::create_dir_all(&dir)?;
            let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
            let api = Arc::new(Api::new(&dir));
            let http = ytm_rs::proxy::http();
            let resolver = Arc::new(Resolver { api: api.clone(), http: http.clone(), solver: ytm_rs::jsc::Solver::new(&dir) });
            let proxy = runtime.block_on(proxy::Proxy::start(resolver.clone()))?;
            let lyrics = lyrics::Client::new(http, &dir);
            Ok(Arc::new(YtmCore { runtime, api, proxy, resolver, lyrics }))
        }
        create(data_dir).map_err(Into::into)
    }

    pub fn set_session_cookies(&self, cookie_header: String) -> Result<(), YtmError> {
        let session = self.runtime.block_on(self.api.session_from_cookie(&cookie_header))?;
        let previous = self.api.account();
        if !self.api.sign_in(session) {
            if let Some(previous) = previous { self.api.sign_in((*previous).clone()); } else { self.api.sign_out(); }
            return Err(YtmError::Failure { message: "Could not save the session in the credential store".into() });
        }
        self.proxy.clear();
        Ok(())
    }
    pub fn clear_session(&self) -> Result<(), YtmError> { self.api.try_sign_out()?; self.proxy.clear(); Ok(()) }
    pub fn is_signed_in(&self) -> bool { self.api.account().is_some() }
    pub fn account_info(&self) -> Result<Option<FfiAccount>, YtmError> {
        if !self.is_signed_in() { return Ok(None); }
        let (name, photo_url) = self.runtime.block_on(ytm::account(&self.api))?;
        Ok(Some(FfiAccount { name, photo_url }))
    }
    pub fn home(&self, mood_params: Option<String>) -> Result<FfiHomePage, YtmError> {
        Ok(self.runtime.block_on(ytm::home(&self.api, mood_params.as_deref(), self.is_signed_in()))?.into())
    }
    pub fn explore(&self) -> Result<FfiExplorePage, YtmError> {
        let (releases, charts, moods) = self.runtime.block_on(async { tokio::try_join!(ytm::new_albums(&self.api, self.is_signed_in()), ytm::charts(&self.api), ytm::moods(&self.api, self.is_signed_in())) })?;
        Ok(FfiExplorePage { new_releases: releases.into_iter().map(Into::into).collect(), chart_tracks: charts.top.into_iter().map(Into::into).collect(), chart_playlists: charts.playlists.into_iter().map(Into::into).collect(), chart_artists: charts.artists, moods: moods.into_iter().map(|g| FfiMoodGroup { title: g.title, moods: g.moods.into_iter().map(|m| FfiMood { title: m.title, params: m.params, color: m.color }).collect() }).collect() })
    }
    pub fn search(&self, query: String) -> Result<FfiSearchResults, YtmError> {
        let auth = self.is_signed_in();
        let (songs, albums, artists, playlists, videos) = self.runtime.block_on(async { tokio::try_join!(ytm::search_songs_page(&self.api, &query, auth), ytm::search_cards(&self.api, &query, ytm::Filter::Albums, auth), ytm::search_cards(&self.api, &query, ytm::Filter::Artists, auth), ytm::search_cards(&self.api, &query, ytm::Filter::Playlists, auth), ytm::search_videos(&self.api, &query, auth)) })?;
        Ok(FfiSearchResults { tracks: songs.tracks.into_iter().map(Into::into).collect(), albums: albums.into_iter().map(Into::into).collect(), artists: artists.into_iter().map(Into::into).collect(), playlists: playlists.into_iter().map(Into::into).collect(), videos: videos.into_iter().map(Into::into).collect(), continuation: songs.continuation })
    }
    pub fn suggest(&self, query: String) -> Result<Vec<String>, YtmError> {
        let (suggestions, _) = self.runtime.block_on(ytm::suggestions(&self.api, &query, self.is_signed_in()))?;
        Ok(suggestions.into_iter().map(|s| s.text).collect())
    }
    pub fn album(&self, id: String) -> Result<FfiCollection, YtmError> { Ok(self.runtime.block_on(ytm::album(&self.api, &id))?.into()) }
    pub fn artist(&self, id: String) -> Result<FfiArtistPage, YtmError> { Ok(self.runtime.block_on(ytm::artist(&self.api, &id, self.is_signed_in()))?.into()) }
    pub fn playlist(&self, id: String) -> Result<FfiCollection, YtmError> { Ok(self.runtime.block_on(ytm::playlist(&self.api, &id, self.is_signed_in(), None))?.into()) }
    pub fn library(&self) -> Result<FfiLibrary, YtmError> {
        let (playlists, albums, artists) = self.runtime.block_on(async { tokio::try_join!(ytm::saved_playlists(&self.api), ytm::saved_albums(&self.api), ytm::subscribed_artists(&self.api)) })?;
        Ok(FfiLibrary { playlists: playlists.into_iter().map(Into::into).collect(), albums: albums.into_iter().map(Into::into).collect(), artists: artists.into_iter().map(Into::into).collect() })
    }
    pub fn history(&self) -> Result<Vec<FfiTrack>, YtmError> { Ok(self.runtime.block_on(ytm::history(&self.api))?.into_iter().map(Into::into).collect()) }
    pub fn radio(&self, video_id: String) -> Result<Vec<FfiTrack>, YtmError> { Ok(self.runtime.block_on(ytm::radio(&self.api, &video_id, None, self.is_signed_in(), 100))?.into_iter().map(Into::into).collect()) }
    pub fn resolve_stream(&self, video_id: String) -> Result<FfiPlaybackStream, YtmError> {
        let stream = self.runtime.block_on(self.resolver.resolve(&video_id))?;
        let (size, content_type) = match &stream.media { Media::File { size, .. } => (Some(*size), "audio/mp4"), Media::Hls { .. } => (None, "application/vnd.apple.mpegurl") };
        let result = FfiPlaybackStream { url: self.proxy.register(video_id, stream.clone()), duration_ms: stream.duration_ms, size, content_type: content_type.into(), loudness_db: stream.loudness_db };
        Ok(result)
    }
    pub fn lyrics(&self, track: FfiTrack) -> Result<FfiLyrics, YtmError> {
        let track: model::Track = track.into();
        let (bare_song, main_artist) = ytm::lyrics_names(&track);
        let artist = track.artist_line();
        let query = lyrics::Query { video_id: &track.id, song: &track.title, artist: &artist, album: track.album.as_ref().map(|a| a.name.as_str()), duration: track.duration, bare_song: &bare_song, main_artist: &main_artist };
        let set = self.runtime.block_on(self.lyrics.fetch(&query, ytm::lyrics(&self.api, &track.id)))?;
        Ok(set.sources.into_iter().find(lyrics::usable).map(Into::into).unwrap_or(FfiLyrics { lines: vec![], sync: FfiLyricsSync::None, provider: None, language: None, songwriters: vec![] }))
    }
    pub fn set_like(&self, video_id: String, liked: bool) -> Result<(), YtmError> { self.runtime.block_on(ytm::set_like(&self.api, &video_id, liked))?; Ok(()) }
}
