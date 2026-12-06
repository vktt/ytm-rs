//! Page types used by the portable parser. The desktop backend owns its UI state.

use std::collections::HashSet;

use crate::model::{self, Card, Target, Thumb, Track};

pub const LIKE_GAP: std::time::Duration = std::time::Duration::from_millis(400);

/// An album or playlist page.
pub struct Collection {
    pub id: String,
    pub is_album: bool,
    /// Album's playlist ID for saving it to the account library.
    pub save_id: Option<String>,
    /// The list's own mix, which its Radio button plays.
    pub mix: Option<String>,
    pub title: String,
    pub subtitle: String,
    /// Album artists / playlist owner named in the subtitle, clickable.
    pub artists: Vec<model::Link>,
    pub description: Option<String>,
    pub thumbs: Vec<Thumb>,
    pub tracks: Vec<Track>,
    /// Each track's playlist entry id, for removing it; empty for albums.
    pub set_ids: Vec<Option<String>>,
    /// The header's count, including unavailable tracks.
    pub count: Option<u64>,
    /// The account's own playlist (editable).
    pub owned: bool,
    /// The owner's available sort orders.
    pub sorts: Vec<PlaylistSort>,
}

/// A saved sort order for the account's own playlist.
pub struct PlaylistSort {
    pub name: String,
    /// The order it loads in now.
    pub on: bool,
    /// The custom order, the one songs can be dragged around in.
    pub manual: bool,
    /// What picking it sends to `browse/edit_playlist`.
    pub actions: serde_json::Value,
}

impl Collection {
    pub fn is_show(&self) -> bool {
        crate::ytm::list_id(&self.id) != self.id
    }

    pub fn item_count(&self, count: u64) -> String {
        if self.is_show() {
            crate::tr!("status-episodes", count = count)
        } else {
            crate::tr!("status-songs", count = count)
        }
    }

    pub fn byline(&self) -> String {
        match self.count {
            Some(n) if self.subtitle.is_empty() => self.item_count(n),
            Some(n) => format!("{} • {}", self.subtitle, self.item_count(n)),
            None => self.subtitle.clone(),
        }
    }

    /// Move a row to a gap and return the moved and following entry IDs.
    pub fn move_row(&mut self, from: usize, gap: usize) -> Option<(String, Option<String>)> {
        let n = self.tracks.len();
        if from >= n || gap > n || self.set_ids.len() != n {
            return None;
        }
        let entry = self.set_ids[from].clone()?;
        let next = if gap < n { Some(self.set_ids[gap].clone()?) } else { None };
        let to = if gap > from { gap - 1 } else { gap };
        let (track, set) = (self.tracks.remove(from), self.set_ids.remove(from));
        self.tracks.insert(to, track);
        self.set_ids.insert(to, set);
        Some((entry, next))
    }

    /// Take sorted row indices out of the collection and its count.
    pub fn remove_rows(&mut self, rows: &[usize]) {
        for &i in rows.iter().rev() {
            if i < self.tracks.len() {
                self.tracks.remove(i);
                if i < self.set_ids.len() {
                    self.set_ids.remove(i);
                }
                self.count = self.count.map(|n| n.saturating_sub(1));
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistReleaseSource {
    pub browse_id: String,
    pub params: String,
    pub continuation: Option<String>,
    pub single: bool,
}

pub type ArtistReleasePage = (Vec<Card>, Option<String>);

pub enum ArtistReleaseLoad {
    Ready(ArtistReleaseSource),
    Loading(ArtistReleaseSource),
    Failed(ArtistReleaseSource),
    Exhausted,
}

pub struct ArtistReleaseShelf {
    pub title: String,
    pub cards: Vec<Card>,
    pub load: ArtistReleaseLoad,
}

impl ArtistReleaseShelf {
    pub fn start(&mut self) -> Option<ArtistReleaseSource> {
        let source = match &self.load {
            ArtistReleaseLoad::Ready(source) | ArtistReleaseLoad::Failed(source) => source.clone(),
            _ => return None,
        };
        self.load = ArtistReleaseLoad::Loading(source.clone());
        Some(source)
    }

    pub fn finish(&mut self, page: Option<ArtistReleasePage>, artist: &model::Link) {
        let ArtistReleaseLoad::Loading(source) = &self.load else { return };
        let Some((cards, next)) = page else {
            self.load = ArtistReleaseLoad::Failed(source.clone());
            return;
        };
        let mut seen: HashSet<String> = self.cards.iter().filter_map(|c| match &c.target {
            Target::Album(id) => Some(id.clone()),
            _ => None,
        }).collect();
        self.cards.extend(cards.into_iter().filter(|c| matches!(&c.target, Target::Album(id) if seen.insert(id.clone())))
            .map(|c| crate::ytm::artist_release_card(c, artist, source.single)));
        self.load = match next {
            Some(next) => ArtistReleaseLoad::Ready(ArtistReleaseSource { continuation: Some(next), ..source.clone() }),
            None => ArtistReleaseLoad::Exhausted,
        };
    }
}

pub struct ArtistPage {
    pub id: String,
    pub name: String,
    pub banner: Vec<Thumb>,
    pub subscribers: Option<u64>,
    /// The account subscribes to it (false signed out).
    pub subscribed: bool,
    /// What subscribing takes; it isn't always the page's id.
    pub channel_id: Option<String>,
    /// The artist's own mix.
    pub mix: Option<String>,
    /// When it was asked for: a later subscribe change outranks `subscribed`.
    pub asked: std::time::Instant,
    pub description: Option<String>,
    pub top: Vec<Track>,
    /// "Top songs" playlist behind the shelf's Show all button.
    pub top_playlist: Option<String>,
    pub releases: Vec<ArtistReleaseShelf>,
    pub videos: Vec<Card>,
    /// Their songs in your library, signed in only.
    pub library: Vec<Card>,
    pub playlists: Vec<Card>,
    pub similar: Vec<Card>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_moves_and_removes_entries_together() {
        let track = |id: &str| Track { id: id.into(), ..Default::default() };
        let mut page = Collection {
            id: "PLtest".into(), is_album: false, save_id: None, mix: None,
            title: String::new(), subtitle: String::new(), artists: vec![],
            description: None, thumbs: vec![], tracks: vec![track("a"), track("b"), track("c")],
            set_ids: vec![Some("one".into()), Some("two".into()), Some("three".into())],
            count: Some(3), owned: true, sorts: vec![],
        };
        assert_eq!(page.move_row(0, 3), Some(("one".into(), None)));
        assert_eq!(page.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
        page.remove_rows(&[1]);
        assert_eq!(page.set_ids, [Some("two".into()), Some("one".into())]);
        assert_eq!(page.count, Some(2));
    }
}
