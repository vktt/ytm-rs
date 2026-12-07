# YTMusic iOS Roadmap

All items live in `ios/` and `crates/ytm-ffi/` so rebasing against upstream `grapedjuice/ytm-rs` stays clean.

## Shipped
- [x] Portable Rust core (`src/lib.rs`, `desktop` feature flag, iOS QuickJS 8 MB stack, iOS Keychain)
- [x] UniFFI Swift bridge (`crates/ytm-ffi`) + local HTTP range proxy (`AVPlayer` compatible)
- [x] Native SwiftUI app (Home, Explore, Search bottom bar, Library, Brand Channel switcher, Now Playing, Lock Screen / AirPods controls, App Icon)
- [x] Instant repeated seeks (eager full-track proxy prefetch + fast seek tolerance)
- [x] Song downloads & offline playback (`.m4a`, offline lyrics, Library › Downloads)

## UX & iOS Roadmap

### Wave 1 — SwiftUI UX & Playback Polish (pure `ios/App/`, zero Rust changes)
1. [x] **Artwork-tinted Now Playing background:** extract dominant colors from album art into an animated blurred gradient behind Now Playing and Lyrics.
2. [x] **Tap-to-seek synced lyrics:** tap any lyric line to seek directly to its timestamp, smooth auto-scroll keeping the active line centered, dimmed non-active lines.
3. [x] **Mini-player gestures & haptics:** swipe left/right on the mini player bar for next/previous track, swipe up to open Now Playing, subtle haptics on transport/Like/download.
4. [x] **Track context menus & swipe actions:** swipe right for Play Next / Add to Queue; long-press menu for Play Next, Add to Queue, Start Radio, Go to Album/Artist, Download/Remove, Share YouTube Music link.
5. [x] **Resume where you left off:** persist queue, current index, and playback position across app launches.
6. [x] **Next-track prefetch:** resolve and warm the local proxy buffer for `currentIndex + 1` ~15 s before track end for near-instant skips.
7. [x] **Sleep timer:** 15 / 30 / 60 min or End of Track in Now Playing.

### Wave 2 — Playlists Management (`crates/ytm-ffi` + SwiftUI)
8. [x] **Add to Playlist / Create Playlist:** expose playlist creation and add/remove track endpoints from `ytm-rs` through `ytm-ffi`, plus an "Add to Playlist" sheet in SwiftUI.

### Wave 3 — Native iOS Extensions (`ios/`)
9. [x] **Dynamic Island / Live Activity:** `ActivityKit` + WidgetKit extension (`YTMusicWidgets`) showing artwork, track title/artist, and playback state on Lock Screen and Dynamic Island.
10. [x] **CarPlay:** `CPTemplateApplicationSceneDelegate` exposing Library, Downloads, and Now Playing templates. *(Note: running CarPlay on a physical head unit requires Apple's CarPlay audio entitlement, which needs a paid Apple Developer account; compiles and stays gated cleanly for free-team signing.)*
