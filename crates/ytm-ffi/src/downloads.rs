use std::{collections::HashMap, io::Write, path::{Path, PathBuf}, sync::{Arc, Mutex}, time::{SystemTime, UNIX_EPOCH}};

use anyhow::{Context, ensure};
use futures_util::StreamExt;

use crate::{FfiDownloadedTrack, FfiLyrics, FfiTrack, YtmCore, playback::Media};

pub struct Downloads {
    dir: PathBuf,
    index: Mutex<()>,
    tracks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

// A unique temporary file prevents interrupted or overlapping writes from becoming a
// playable file. Drop also cleans up on errors and cancellation.
struct AtomicFile { path: PathBuf, file: std::fs::File }
impl AtomicFile {
    fn new(target: &Path) -> anyhow::Result<Self> {
        let path = target.with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok(Self { path, file })
    }
    fn commit(mut self, target: &Path) -> anyhow::Result<()> {
        self.file.flush()?;
        self.file.sync_all()?;
        std::fs::rename(&self.path, target)?;
        Ok(())
    }
}
impl Drop for AtomicFile { fn drop(&mut self) { let _ = std::fs::remove_file(&self.path); } }

fn valid_id(id: &str) -> anyhow::Result<()> {
    ensure!(!id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "Invalid video ID");
    Ok(())
}

impl Downloads {
    pub fn new(data_dir: &Path) -> anyhow::Result<Self> {
        let dir = data_dir.join("downloads");
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir, index: Mutex::new(()), tracks: Mutex::new(HashMap::new()) })
    }
    fn path(&self, id: &str, extension: &str) -> PathBuf { self.dir.join(format!("{id}.{extension}")) }
    fn track_lock(&self, id: &str) -> Arc<Mutex<()>> {
        self.tracks.lock().unwrap_or_else(|e| e.into_inner()).entry(id.to_owned()).or_default().clone()
    }
    fn write(&self, target: &Path, bytes: &[u8]) -> anyhow::Result<()> {
        let mut file = AtomicFile::new(target)?;
        file.file.write_all(bytes)?;
        file.commit(target)
    }
    fn read_index(&self) -> anyhow::Result<Vec<FfiDownloadedTrack>> {
        match std::fs::read(self.dir.join("index.json")) {
            Ok(data) => Ok(serde_json::from_slice(&data).context("Invalid downloads index")?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.into()),
        }
    }
    fn write_index(&self, entries: &[FfiDownloadedTrack]) -> anyhow::Result<()> {
        self.write(&self.dir.join("index.json"), &serde_json::to_vec(entries)?)
    }
    fn list_locked(&self) -> anyhow::Result<Vec<FfiDownloadedTrack>> {
        let mut entries = self.read_index()?;
        let old_len = entries.len();
        entries.retain(|entry| valid_id(&entry.track.id).is_ok() && self.path(&entry.track.id, "m4a").is_file());
        // App sandbox paths can change after an upgrade or restore.
        for entry in &mut entries {
            entry.file_path = self.path(&entry.track.id, "m4a").to_string_lossy().into_owned();
            let artwork = self.path(&entry.track.id, "jpg");
            entry.artwork_path = artwork.is_file().then(|| artwork.to_string_lossy().into_owned());
        }
        if entries.len() != old_len { self.write_index(&entries)?; }
        Ok(entries)
    }
    pub fn list(&self) -> anyhow::Result<Vec<FfiDownloadedTrack>> {
        let _guard = self.index.lock().unwrap_or_else(|e| e.into_inner());
        self.list_locked()
    }
    pub fn find(&self, id: &str) -> anyhow::Result<Option<FfiDownloadedTrack>> {
        valid_id(id)?;
        Ok(self.list()?.into_iter().find(|entry| entry.track.id == id))
    }
    pub fn lyrics(&self, id: &str) -> anyhow::Result<Option<FfiLyrics>> {
        valid_id(id)?;
        if self.find(id)?.is_none() { return Ok(None); }
        match std::fs::read(self.path(id, "lyrics.json")) {
            Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn delete(&self, id: &str) -> anyhow::Result<()> {
        valid_id(id)?;
        let lock = self.track_lock(id);
        let _track = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.read_index()?;
        entries.retain(|entry| entry.track.id != id);
        self.write_index(&entries)?;
        for ext in ["m4a", "jpg", "lyrics.json"] {
            match std::fs::remove_file(self.path(id, ext)) {
                Ok(()) => {}, Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}, Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    pub fn download(&self, core: &YtmCore, track: FfiTrack) -> anyhow::Result<FfiDownloadedTrack> {
        let id = &track.id;
        valid_id(id)?;
        let lock = self.track_lock(id);
        let _track = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = self.find(id)? { return Ok(entry); }
        let resolved = core.runtime.block_on(core.resolver.resolve_download(id))?;
        let Media::File { size, .. } = &resolved.media else { anyhow::bail!("A progressive AAC stream is unavailable") };
        let size = *size;
        ensure!(size > 0, "The audio stream is empty");
        let duration_ms = resolved.duration_ms;
        core.runtime.block_on(core.proxy.ensure_running())?;
        let url = core.proxy.register(id.clone(), resolved);
        let audio_path = self.path(id, "m4a");
        let result = core.runtime.block_on(async {
            let client = reqwest::Client::builder().no_proxy().build()?;
            let response = client.get(&url).send().await?.error_for_status()?;
            ensure!(response.content_length() == Some(size), "Unexpected audio length");
            let mut file = AtomicFile::new(&audio_path)?;
            let mut stream = response.bytes_stream();
            let mut received = 0u64;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk?;
                received = received.checked_add(chunk.len() as u64).context("Audio is too large")?;
                ensure!(received <= size, "Unexpected audio length");
                file.file.write_all(&chunk)?;
            }
            ensure!(received == size, "Incomplete audio download");
            file.commit(&audio_path)
        });
        core.proxy.release(&url);
        result?;
        let artwork = self.path(id, "jpg");
        if let Some(thumb) = track.thumbs.last() {
            let bytes = core.runtime.block_on(async {
                let response = core.resolver.http.get(&thumb.url).timeout(std::time::Duration::from_secs(10)).send().await.ok()?.error_for_status().ok()?;
                if response.content_length().is_some_and(|n| n > 10 * 1024 * 1024) { return None; }
                let mut stream = response.bytes_stream();
                let mut bytes = Vec::new();
                while let Some(chunk) = stream.next().await {
                    let chunk = chunk.ok()?;
                    if bytes.len() + chunk.len() > 10 * 1024 * 1024 { return None; }
                    bytes.extend_from_slice(&chunk);
                }
                Some(bytes)
            });
            if let Some(bytes) = bytes { let _ = self.write(&artwork, &bytes); }
        }
        let lyrics = core.runtime.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(20), core.fetch_lyrics(track.clone())).await });
        if let Ok(Ok(lyrics)) = lyrics && !lyrics.lines.is_empty() && let Ok(bytes) = serde_json::to_vec(&lyrics) {
            let _ = self.write(&self.path(id, "lyrics.json"), &bytes);
        }
        let entry = FfiDownloadedTrack { track: track.clone(), file_path: audio_path.to_string_lossy().into_owned(), artwork_path: artwork.is_file().then(|| artwork.to_string_lossy().into_owned()), size_bytes: size, downloaded_at_unix: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(), duration_ms };
        let _index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.read_index()?;
        entries.retain(|e| e.track.id != *id);
        entries.push(entry.clone());
        self.write_index(&entries)?;
        Ok(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (PathBuf, Downloads) {
        let dir = std::env::current_dir().unwrap().join("target").join(format!("downloads-test-{}", uuid::Uuid::new_v4()));
        let downloads = Downloads::new(&dir).unwrap();
        (dir, downloads)
    }
    fn entry(downloads: &Downloads, id: &str) -> FfiDownloadedTrack {
        FfiDownloadedTrack { track: ytm_rs::model::Track { id: id.into(), title: "Song".into(), ..Default::default() }.into(), file_path: downloads.path(id, "m4a").to_string_lossy().into_owned(), artwork_path: None, size_bytes: 5, downloaded_at_unix: 123, duration_ms: 5000 }
    }

    #[test]
    fn atomic_write_never_publishes_partial_data() {
        let (dir, downloads) = setup();
        let path = downloads.path("song", "m4a");
        {
            let mut partial = AtomicFile::new(&path).unwrap();
            partial.file.write_all(b"partial").unwrap();
            assert!(!path.exists());
        }
        assert_eq!(std::fs::read_dir(&downloads.dir).unwrap().count(), 0);
        downloads.write(&path, b"complete").unwrap();
        {
            let mut partial = AtomicFile::new(&path).unwrap();
            partial.file.write_all(b"replacement").unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"complete");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn index_persists_filters_missing_files_and_delete_removes_assets() {
        let (dir, downloads) = setup();
        downloads.write(&downloads.path("one", "m4a"), b"audio").unwrap();
        downloads.write(&downloads.path("one", "jpg"), b"image").unwrap();
        let lyrics = FfiLyrics { lines: vec![crate::FfiLyricLine { start_ms: 42, duration_ms: 100, text: "hello".into(), instrumental: false, parts: vec![crate::FfiLyricPart { start_ms: 50, duration_ms: 80, text: "hello".into(), background: false }], agent: None, romanization: None }], sync: crate::FfiLyricsSync::Word, provider: None, language: None, songwriters: vec![] };
        downloads.write(&downloads.path("one", "lyrics.json"), &serde_json::to_vec(&lyrics).unwrap()).unwrap();
        downloads.write(&downloads.path("two", "m4a"), b"audio").unwrap();
        downloads.write_index(&[entry(&downloads, "one"), entry(&downloads, "two")]).unwrap();
        drop(downloads);
        let downloads = Downloads::new(&dir).unwrap();
        assert_eq!(downloads.list().unwrap().len(), 2);
        assert_eq!(downloads.lyrics("one").unwrap().unwrap().lines[0].parts[0].start_ms, 50);
        std::fs::remove_file(downloads.path("two", "m4a")).unwrap();
        assert_eq!(downloads.list().unwrap().len(), 1);
        assert_eq!(downloads.read_index().unwrap().len(), 1);
        assert!(downloads.find("two").unwrap().is_none());
        assert!(downloads.delete("../one").is_err());
        downloads.delete("one").unwrap();
        assert!(downloads.list().unwrap().is_empty());
        for ext in ["m4a", "jpg", "lyrics.json"] { assert!(!downloads.path("one", ext).exists()); }
        assert!(downloads.lyrics("one").unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
