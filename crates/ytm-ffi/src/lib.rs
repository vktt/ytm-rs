//! Swift-facing bridge to the portable ytm-rs core.
mod playback;
mod proxy;
mod types;
mod downloads;
mod playlists;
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
    downloads: downloads::Downloads,
    channels: std::sync::Mutex<Option<(u64, Vec<Option<String>>)>>,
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
            let downloads = downloads::Downloads::new(&dir)?;
            Ok(Arc::new(YtmCore { runtime, api, proxy, resolver, lyrics, downloads, channels: std::sync::Mutex::new(None) }))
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
        Ok(())
    }
    pub fn clear_session(&self) -> Result<(), YtmError> { self.api.try_sign_out()?; Ok(()) }
    pub fn is_signed_in(&self) -> bool { self.api.account().is_some() }
    pub fn account_info(&self) -> Result<Option<FfiAccount>, YtmError> {
        if !self.is_signed_in() { return Ok(None); }
        let (name, photo_url) = self.runtime.block_on(ytm::account(&self.api))?;
        Ok(Some(FfiAccount { name, photo_url }))
    }
    pub fn channels(&self) -> Result<Vec<FfiChannel>, YtmError> {
        let epoch = self.api.epoch();
        let list = self.runtime.block_on(ytm::channels(&self.api))?;
        if self.api.epoch() != epoch { return Err(YtmError::Failure { message: "The account changed. Please try again.".into() }); }
        let current = self.api.account().and_then(|s| s.channel().map(str::to_owned));
        let channels = ffi_channels(list, current);
        *self.channels.lock().unwrap_or_else(|e| e.into_inner()) = Some((epoch, channels.iter().map(|c| c.page_id.clone()).collect()));
        Ok(channels)
    }
    pub fn switch_channel(&self, page_id: Option<String>) -> Result<(), YtmError> {
        let channels = self.channels.lock().unwrap_or_else(|e| e.into_inner());
        let (epoch, ids) = channels.as_ref().ok_or_else(|| YtmError::Failure { message: "Refresh the channel list first.".into() })?;
        if !ids.contains(&page_id) { return Err(YtmError::Failure { message: "This channel is no longer available.".into() }); }
        self.api.switch_channel(page_id, *epoch)?;
        Ok(())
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
    pub fn user_playlists(&self) -> Result<Vec<FfiCard>, YtmError> {
        Ok(self.runtime.block_on(playlists::user_playlists(&self.api))?.into_iter().map(Into::into).collect())
    }
    pub fn create_playlist(&self, title: String, description: String, privacy: String, video_ids: Vec<String>) -> Result<String, YtmError> {
        Ok(self.runtime.block_on(playlists::create(&self.api, &title, &description, &privacy, &video_ids))?)
    }
    pub fn add_to_playlist(&self, playlist_id: String, video_id: String) -> Result<(), YtmError> {
        self.runtime.block_on(ytm::add_videos(&self.api, &playlist_id, &[video_id], ytm::Duplicates::Skip))?;
        Ok(())
    }
    pub fn remove_from_playlist(&self, playlist_id: String, video_id: String, set_video_id: String) -> Result<(), YtmError> {
        self.runtime.block_on(ytm::remove_videos(&self.api, &playlist_id, &[(video_id, set_video_id)]))?;
        Ok(())
    }
    pub fn history(&self) -> Result<Vec<FfiTrack>, YtmError> { Ok(self.runtime.block_on(ytm::history(&self.api))?.into_iter().map(Into::into).collect()) }
    pub fn radio(&self, video_id: String) -> Result<Vec<FfiTrack>, YtmError> { Ok(self.runtime.block_on(ytm::radio(&self.api, &video_id, None, self.is_signed_in(), 100))?.into_iter().map(Into::into).collect()) }
    pub fn resolve_stream(&self, video_id: String) -> Result<FfiPlaybackStream, YtmError> {
        let stream = self.runtime.block_on(self.resolver.resolve(&video_id))?;
        self.runtime.block_on(self.proxy.ensure_running())?;
        Ok(self.playback_stream(video_id, stream))
    }
    pub fn resolve_stream_fallback(&self, video_id: String) -> Result<FfiPlaybackStream, YtmError> {
        let stream = self.runtime.block_on(async {
            match self.resolver.resolve_from(playback::Source::Hls, &video_id).await {
                Ok(stream) => Ok(stream),
                Err(_) => self.resolver.resolve(&video_id).await,
            }
        })?;
        self.runtime.block_on(self.proxy.ensure_running())?;
        Ok(self.playback_stream(video_id, stream))
    }
    pub fn release_stream(&self, url: String) { self.proxy.release(&url); }
    pub fn download_track(&self, track: FfiTrack) -> Result<FfiDownloadedTrack, YtmError> { self.downloads.download(self, track).map_err(Into::into) }
    pub fn list_downloads(&self) -> Result<Vec<FfiDownloadedTrack>, YtmError> { self.downloads.list().map_err(Into::into) }
    pub fn downloaded_track(&self, video_id: String) -> Result<Option<FfiDownloadedTrack>, YtmError> { self.downloads.find(&video_id).map_err(Into::into) }
    pub fn delete_download(&self, video_id: String) -> Result<(), YtmError> { self.downloads.delete(&video_id).map_err(Into::into) }
    pub fn offline_lyrics(&self, video_id: String) -> Result<Option<FfiLyrics>, YtmError> { self.downloads.lyrics(&video_id).map_err(Into::into) }
    pub fn lyrics(&self, track: FfiTrack) -> Result<FfiLyrics, YtmError> {
        Ok(self.runtime.block_on(self.fetch_lyrics(track))?)
    }
    pub fn set_like(&self, video_id: String, liked: bool) -> Result<(), YtmError> { self.runtime.block_on(ytm::set_like(&self.api, &video_id, liked))?; Ok(()) }
}

fn ffi_channels(list: Vec<ytm::Channel>, current: Option<String>) -> Vec<FfiChannel> {
    list.into_iter().map(|c| FfiChannel { is_selected: c.page_id == current, name: c.name, handle: c.handle, avatar_url: c.avatar_url, page_id: c.page_id }).collect()
}

impl YtmCore {
    async fn fetch_lyrics(&self, track: FfiTrack) -> anyhow::Result<FfiLyrics> {
        let track: model::Track = track.into();
        let (bare_song, main_artist) = ytm::lyrics_names(&track);
        let artist = track.artist_line();
        let query = lyrics::Query { video_id: &track.id, song: &track.title, artist: &artist, album: track.album.as_ref().map(|a| a.name.as_str()), duration: track.duration, bare_song: &bare_song, main_artist: &main_artist };
        let set = self.lyrics.fetch(&query, ytm::lyrics(&self.api, &track.id)).await?;
        Ok(set.sources.into_iter().find(lyrics::usable).map(Into::into).unwrap_or(FfiLyrics { lines: vec![], sync: FfiLyricsSync::None, provider: None, language: None, songwriters: vec![] }))
    }
    fn playback_stream(&self, video_id: String, stream: playback::Resolved) -> FfiPlaybackStream {
        let (size, content_type) = match &stream.media { Media::File { size, .. } => (Some(*size), "audio/mp4"), Media::Hls { .. } => (None, "application/vnd.apple.mpegurl") };
        FfiPlaybackStream { url: self.proxy.register(video_id, stream.clone()), duration_ms: stream.duration_ms, size, content_type: content_type.into(), loudness_db: stream.loudness_db }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_selection_marks_the_persisted_page() {
        let list = vec![
            ytm::Channel { name: "Personal".into(), handle: None, avatar_url: None, has_channel: true, page_id: None },
            ytm::Channel { name: "Brand".into(), handle: Some("@brand".into()), avatar_url: Some("https://example.com/avatar".into()), has_channel: true, page_id: Some("brand".into()) },
        ];
        let channels = ffi_channels(list.clone(), Some("brand".into()));
        assert!(!channels[0].is_selected);
        assert!(channels[1].is_selected);
        assert_eq!(channels[1].handle.as_deref(), Some("@brand"));
        assert_eq!(channels[1].avatar_url.as_deref(), Some("https://example.com/avatar"));
        assert!(ffi_channels(list, None)[0].is_selected);
    }

    #[test]
    fn switching_channel_is_persisted_and_rejects_stale_lists() {
        let dir = std::env::current_dir().unwrap().join("target").join(format!("channel-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let core = YtmCore::new(dir.to_string_lossy().into_owned()).unwrap();
        assert!(core.api.sign_in(ytm_rs::webmusic::Session::new("SAPISID=test".into(), 0, None)));
        let epoch = core.api.epoch();
        *core.channels.lock().unwrap() = Some((epoch, vec![None, Some("brand".into())]));
        assert!(core.switch_channel(Some("other".into())).is_err());
        core.switch_channel(Some("brand".into())).unwrap();
        assert_eq!(core.api.account().unwrap().channel(), Some("brand"));
        assert_eq!(Api::new(&dir).account().unwrap().channel(), Some("brand"));
        assert!(core.switch_channel(None).is_err());
        *core.channels.lock().unwrap() = Some((core.api.epoch(), vec![None, Some("brand".into())]));
        core.switch_channel(None).unwrap();
        assert_eq!(Api::new(&dir).account().unwrap().channel(), None);
        core.api.try_sign_out().unwrap();
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn playlist_operations_require_a_signed_in_account() {
        let dir = std::env::current_dir().unwrap().join("target").join(format!("playlist-test-{}", uuid::Uuid::new_v4()));
        let core = YtmCore::new(dir.to_string_lossy().into_owned()).unwrap();
        assert!(core.user_playlists().is_err());
        assert!(core.create_playlist("Mix".into(), "".into(), "PRIVATE".into(), vec!["song".into()]).is_err());
        assert!(core.add_to_playlist("PLone".into(), "song".into()).is_err());
        assert!(core.remove_from_playlist("PLone".into(), "song".into(), "entry".into()).is_err());
        drop(core);
        std::fs::remove_dir(dir.join("downloads")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
