use ytm_rs::{backend, lyrics, model, ytm};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FfiLink { pub name: String, pub id: Option<String> }

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FfiThumb { pub url: String, pub width: u32, pub height: u32 }

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FfiTrack {
    pub id: String,
    pub title: String,
    pub artists: Vec<FfiLink>,
    pub album: Option<FfiLink>,
    pub duration: Option<u32>,
    pub thumbs: Vec<FfiThumb>,
    pub track_number: Option<u16>,
    pub plays: Option<u64>,
    pub music_video: bool,
    pub video: bool,
    pub explicit: bool,
    pub stands_for: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FfiDownloadedTrack { pub track: FfiTrack, pub file_path: String, pub artwork_path: Option<String>, pub size_bytes: u64, pub downloaded_at_unix: u64, pub duration_ms: u64 }

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiTarget { Song { track: FfiTrack }, Album { id: String }, Playlist { id: String }, Artist { id: String } }

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCard {
    pub title: String,
    pub subtitle: String,
    pub thumbs: Vec<FfiThumb>,
    pub target: FfiTarget,
    pub round: bool,
    pub links: Vec<FfiLink>,
    pub album: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiShelf { pub title: String, pub strapline: Option<String>, pub strap_thumb: Option<String>, pub own: bool, pub cards: Vec<FfiCard>, pub tracks: Vec<FfiTrack>, pub rows: u32 }

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiChip { pub title: String, pub params: Option<String>, pub selected: bool }

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiHomePage { pub chips: Vec<FfiChip>, pub shelves: Vec<FfiShelf>, pub continuation: Option<String> }

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiMood { pub title: String, pub params: String, pub color: u32 }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiMoodGroup { pub title: String, pub moods: Vec<FfiMood> }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiExplorePage { pub new_releases: Vec<FfiCard>, pub chart_tracks: Vec<FfiTrack>, pub chart_playlists: Vec<FfiCard>, pub chart_artists: Vec<String>, pub moods: Vec<FfiMoodGroup> }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSearchResults { pub tracks: Vec<FfiTrack>, pub albums: Vec<FfiCard>, pub artists: Vec<FfiCard>, pub playlists: Vec<FfiCard>, pub videos: Vec<FfiTrack>, pub continuation: Option<String> }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCollection { pub id: String, pub is_album: bool, pub save_id: Option<String>, pub mix: Option<String>, pub title: String, pub subtitle: String, pub artists: Vec<FfiLink>, pub description: Option<String>, pub thumbs: Vec<FfiThumb>, pub tracks: Vec<FfiTrack>, pub set_ids: Vec<Option<String>>, pub count: Option<u64>, pub owned: bool }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiArtistPage { pub id: String, pub name: String, pub banner: Vec<FfiThumb>, pub subscribers: Option<u64>, pub subscribed: bool, pub channel_id: Option<String>, pub mix: Option<String>, pub description: Option<String>, pub top: Vec<FfiTrack>, pub top_playlist: Option<String>, pub releases: Vec<FfiShelf>, pub videos: Vec<FfiCard>, pub library: Vec<FfiCard>, pub playlists: Vec<FfiCard>, pub similar: Vec<FfiCard> }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiLibrary { pub playlists: Vec<FfiCard>, pub albums: Vec<FfiCard>, pub artists: Vec<FfiCard> }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPlaybackStream { pub url: String, pub duration_ms: u64, pub size: Option<u64>, pub content_type: String, pub loudness_db: Option<f32> }
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FfiLyricPart { pub start_ms: i32, pub duration_ms: i32, pub text: String, pub background: bool }
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FfiLyricLine { pub start_ms: i32, pub duration_ms: i32, pub text: String, pub instrumental: bool, pub parts: Vec<FfiLyricPart>, pub agent: Option<String>, pub romanization: Option<String> }
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum FfiLyricsSync { None, Line, Word }
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FfiLyrics { pub lines: Vec<FfiLyricLine>, pub sync: FfiLyricsSync, pub provider: Option<String>, pub language: Option<String>, pub songwriters: Vec<String> }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiAccount { pub name: Option<String>, pub photo_url: Option<String> }
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiChannel { pub name: String, pub handle: Option<String>, pub avatar_url: Option<String>, pub page_id: Option<String>, pub is_selected: bool }

impl From<model::Link> for FfiLink { fn from(v: model::Link) -> Self { Self { name: v.name, id: v.id } } }
impl From<FfiLink> for model::Link { fn from(v: FfiLink) -> Self { Self { name: v.name, id: v.id } } }
impl From<model::Thumb> for FfiThumb { fn from(v: model::Thumb) -> Self { Self { url: v.url, width: v.width, height: v.height } } }
impl From<FfiThumb> for model::Thumb { fn from(v: FfiThumb) -> Self { Self { url: v.url, width: v.width, height: v.height } } }
impl From<model::Track> for FfiTrack {
    fn from(v: model::Track) -> Self { Self { id: v.id, title: v.title, artists: v.artists.into_iter().map(Into::into).collect(), album: v.album.map(Into::into), duration: v.duration, thumbs: v.thumbs.into_iter().map(Into::into).collect(), track_number: v.track_nr, plays: v.plays, music_video: v.music_video, video: v.video, explicit: v.explicit, stands_for: v.stands_for } }
}
impl From<FfiTrack> for model::Track {
    fn from(v: FfiTrack) -> Self { Self { id: v.id, title: v.title, artists: v.artists.into_iter().map(Into::into).collect(), album: v.album.map(Into::into), duration: v.duration, thumbs: v.thumbs.into_iter().map(Into::into).collect(), track_nr: v.track_number, plays: v.plays, music_video: v.music_video, video: v.video, explicit: v.explicit, stands_for: v.stands_for } }
}
impl From<model::Card> for FfiCard {
    fn from(v: model::Card) -> Self { Self { title: v.title, subtitle: v.subtitle, thumbs: v.thumbs.into_iter().map(Into::into).collect(), target: match v.target { model::Target::Song(track) => FfiTarget::Song { track: track.into() }, model::Target::Album(id) => FfiTarget::Album { id }, model::Target::Playlist(id) => FfiTarget::Playlist { id }, model::Target::Artist(id) => FfiTarget::Artist { id } }, round: v.round, links: v.links.into_iter().map(Into::into).collect(), album: v.album } }
}
impl From<model::Shelf> for FfiShelf {
    fn from(v: model::Shelf) -> Self { let (cards, tracks, rows) = match v.kind { model::ShelfKind::Cards(c) => (c.into_iter().map(Into::into).collect(), vec![], 0), model::ShelfKind::Songs { tracks, rows } => (vec![], tracks.into_iter().map(Into::into).collect(), rows as u32) }; Self { title: v.title, strapline: v.strapline, strap_thumb: v.strap_thumb, own: v.own, cards, tracks, rows } }
}
impl From<ytm::HomePage> for FfiHomePage { fn from(v: ytm::HomePage) -> Self { Self { chips: v.chips.into_iter().map(|c| FfiChip { title: c.title, params: c.params, selected: c.selected }).collect(), shelves: v.shelves.into_iter().map(Into::into).collect(), continuation: v.continuation } } }
impl From<backend::Collection> for FfiCollection { fn from(v: backend::Collection) -> Self { Self { id: v.id, is_album: v.is_album, save_id: v.save_id, mix: v.mix, title: v.title, subtitle: v.subtitle, artists: v.artists.into_iter().map(Into::into).collect(), description: v.description, thumbs: v.thumbs.into_iter().map(Into::into).collect(), tracks: v.tracks.into_iter().map(Into::into).collect(), set_ids: v.set_ids, count: v.count, owned: v.owned } } }
impl From<backend::ArtistPage> for FfiArtistPage { fn from(v: backend::ArtistPage) -> Self { Self { id: v.id, name: v.name, banner: v.banner.into_iter().map(Into::into).collect(), subscribers: v.subscribers, subscribed: v.subscribed, channel_id: v.channel_id, mix: v.mix, description: v.description, top: v.top.into_iter().map(Into::into).collect(), top_playlist: v.top_playlist, releases: v.releases.into_iter().map(|s| FfiShelf { title: s.title, strapline: None, strap_thumb: None, own: false, cards: s.cards.into_iter().map(Into::into).collect(), tracks: vec![], rows: 0 }).collect(), videos: v.videos.into_iter().map(Into::into).collect(), library: v.library.into_iter().map(Into::into).collect(), playlists: v.playlists.into_iter().map(Into::into).collect(), similar: v.similar.into_iter().map(Into::into).collect() } } }
impl From<lyrics::Lyrics> for FfiLyrics { fn from(v: lyrics::Lyrics) -> Self { Self { lines: v.lines.into_iter().map(|l| FfiLyricLine { start_ms: l.start, duration_ms: l.dur, text: l.text, instrumental: l.instrumental, parts: l.parts.into_iter().map(|p| FfiLyricPart { start_ms: p.start, duration_ms: p.dur, text: p.text, background: p.bg }).collect(), agent: l.agent, romanization: l.romanization }).collect(), sync: match v.sync { lyrics::Sync::None => FfiLyricsSync::None, lyrics::Sync::Line => FfiLyricsSync::Line, lyrics::Sync::Word => FfiLyricsSync::Word }, provider: Some(v.provider.name().to_owned()), language: v.language, songwriters: v.songwriters } } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn track_round_trip_preserves_metadata() {
        let track = model::Track { id: "id".into(), title: "title".into(), artists: vec![model::Link { name: "artist".into(), id: Some("artist-id".into()) }], duration: Some(123), explicit: true, thumbs: vec![model::Thumb { url: "url".into(), width: 10, height: 20 }], ..Default::default() };
        assert_eq!(model::Track::from(FfiTrack::from(track.clone())), track);
    }
    #[test]
    fn song_card_keeps_its_track() {
        let c = model::Card { title: "title".into(), subtitle: "artist".into(), thumbs: vec![], target: model::Target::Song(model::Track { id: "song".into(), ..Default::default() }), round: false, links: vec![], album: None };
        assert!(matches!(FfiCard::from(c).target, FfiTarget::Song { track } if track.id == "song"));
    }
    #[test]
    fn collection_preserves_playlist_entry_ids_by_row() {
        let collection = backend::Collection {
            id: "PLone".into(), is_album: false, save_id: None, mix: None, title: "Mix".into(), subtitle: String::new(), artists: vec![], description: None, thumbs: vec![],
            tracks: vec![model::Track { id: "song".into(), ..Default::default() }, model::Track { id: "song".into(), ..Default::default() }],
            set_ids: vec![Some("first".into()), Some("second".into())], count: Some(2), owned: true, sorts: vec![],
        };
        let ffi = FfiCollection::from(collection);
        assert_eq!(ffi.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["song", "song"]);
        assert_eq!(ffi.set_ids, [Some("first".into()), Some("second".into())]);
    }
    #[test]
    fn word_timing_survives_conversion() {
        let lyrics = lyrics::Lyrics { lines: vec![lyrics::Line { start: 100, dur: 500, text: "hello".into(), parts: vec![lyrics::Part { start: 120, dur: 250, text: "hello".into(), bg: false }], ..Default::default() }], sync: lyrics::Sync::Word, provider: lyrics::Provider::YoutubePlain, language: None, songwriters: vec![], unison: None };
        let ffi = FfiLyrics::from(lyrics);
        assert!(matches!(ffi.sync, FfiLyricsSync::Word));
        assert_eq!((ffi.lines[0].parts[0].start_ms, ffi.lines[0].parts[0].duration_ms), (120, 250));
    }
}
