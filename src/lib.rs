//! Platform-independent pieces of the YouTube Music client.

pub mod i18n;
pub mod cache;
#[path = "core_backend.rs"]
pub mod backend;
pub mod innertube;
pub mod jsc;
pub mod jam_link;
pub mod link;
use jam_link as deeplink;
pub mod locale;
pub mod lyrics;
pub mod lyrics_cache;
pub mod model;
pub mod proxy;
pub mod vault;
pub mod webmusic;
pub mod ytm;
pub mod ytmapi;

// The desktop implementation launches a separate WebView process. Library users
// can still use the YouTube and LRCLib providers without that integration.
mod turnstile {
    pub fn obtain(_profile_dir: std::path::PathBuf) -> anyhow::Result<String> {
        anyhow::bail!("lyrics verification is unavailable in the library")
    }
}

/// Milliseconds since 1970, or zero if the system clock is before then.
pub fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Seconds since 1970.
pub fn unix_secs() -> u64 {
    unix_ms() / 1000
}
