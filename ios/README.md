# YTMusic for iOS (SwiftUI + `ytm-rs` Rust Core)

A native SwiftUI iOS client powered by `ytm-rs`'s pure-Rust YouTube Music engine via UniFFI. All iOS code lives in `ios/` and `crates/ytm-ffi/`, keeping upstream `src/` flat and easy to merge.

## Features

### Sign-In & Multi-Channel Accounts
- **Google sign-in (`WKWebView`):** native in-app Google login that captures `music.youtube.com` session cookies (including `HttpOnly`) and stores credentials in the iOS Keychain.
- **Brand account / channel switcher:** lists all channels under one Google login (with channel avatars) and switches `X-Goog-PageId` on the fly; auto-prompts after sign-in when multiple libraries exist.

### Browse, Search & Library
- **Home & Explore:** mood filter chips, horizontal card shelves, quick picks, and pull-to-refresh.
- **Bottom-anchored Search:** persistent thumb-level search bar above the tab bar / keyboard with live search suggestions and grouped results (Songs, Albums, Artists, Playlists).
- **Detail pages:** Album, Playlist, and Artist pages (top songs, releases, similar artists) with Play, Shuffle, and Download All actions.
- **Library & History:** saved playlists, albums, artists, listening history, and an offline-capable **Downloads** section.
- **Playlist management:** view editable user playlists, create new playlists (Private / Unlisted / Public), and add or remove songs directly from Now Playing (`AddToPlaylistSheet`).

### Playback, Seeking & Offline Mode
- **Native iOS audio (`AVPlayer`):** background audio (`UIBackgroundModes: audio`), Lock Screen / Control Center / AirPods controls (`MPNowPlayingInfoCenter` & `MPRemoteCommandCenter`), AirPlay picker (`AVRoutePickerView`), phone-call interruption handling, and auto-pause on headphone unplug.
- **Fast local loopback proxy (`crates/ytm-ffi`):** serves `googlevideo` AAC/MP4 and HLS streams over `127.0.0.1` with proper `User-Agent` headers, HTTP `206 Partial Content` / multipart ranges, automatic HTTP 403 URL refresh, and HLS recovery fallback.
- **Instant repeated seeks:** eager full-track background block prefetch (for tracks ≤ 32 MiB) plus relaxed seek tolerance (`0.5 s`) so scrubbing and repeated seeks hit local cache immediately.
- **Next-track prefetch:** warms the next track in the queue ahead of track end for fast skips.
- **Song downloads & offline playback:** atomic `.m4a` audio downloads + cover art + cached lyrics stored under `Application Support/ytm-rs/downloads/`; plays directly from local `file://` URLs with airplane mode on, with swipe-to-delete and storage size tracking.
- **Queue & session persistence:** Up Next queue, shuffle, repeat (Off / All / One), Radio autoplay, and automatic saving/restoring of queue, track index, and timestamp across app launches.

### Now Playing & UX Polish
- **Artwork-tinted Now Playing:** extracts dominant colors from the active album cover into an animated blurred gradient behind Now Playing and Lyrics.
- **Tap-to-seek synced lyrics:** multi-provider synced lyrics (via `ytm-rs`'s lyrics engine + offline cache), auto-scrolling to keep the active line centered, with tap-any-line to seek.
- **Mini-player gestures & haptics:** swipe left/right on the mini player bar for next/previous track, swipe up to open Now Playing, and subtle haptic feedback on transport, Like, and Download actions.
- **Track swipe actions & context menus:** swipe right for Play Next / Add to Queue; long-press for Play Next, Add to Queue, Start Radio, Go to Album/Artist, Download/Remove, and Share YouTube Music link.
- **Sleep timer:** 15 / 30 / 60 min or End of Track countdown.
- **App icon:** 1024×1024 iOS App Icon derived from `ytm-rs`'s desktop artwork.

### iOS System Extensions
- **Dynamic Island & Live Activities (`YTMusicWidgets`):** `ActivityKit` + WidgetKit extension displaying track title, artist, thumbnail artwork, and live playback progress on the Lock Screen and Dynamic Island.
- **CarPlay (`CarPlaySceneDelegate`):** `CPTemplateApplicationSceneDelegate` exposing **Downloads** (works offline), **Library** (playlists & history), and **Now Playing**.

---

## Architecture

- **`src/lib.rs` & `Cargo.toml` (`default = ["desktop"]`):** exposes `ytm-rs`'s non-UI Rust core (`ytm`, `ytmapi`, `innertube`, `webmusic`, `jsc` with embedded QuickJS and an 8 MB iOS worker stack, `hls`, `lyrics`, `lyrics_cache`, `vault`) without `egui`/`eframe`.
- **`crates/ytm-ffi/`:** standalone UniFFI crate wrapping `ytm-rs` with `default-features = false`, hosting the local loopback HTTP range proxy, offline download manager, and playlist/channel FFI bindings.
- **`ios/`:** XcodeGen project (`project.yml`), SwiftUI app (`ios/App/`), shared Live Activity models (`ios/Shared/`), and WidgetKit extension (`ios/WidgetExtension/`).

---

## Build & Install

Prerequisites: Xcode with iOS SDK, `xcodegen` (`brew install xcodegen`), `libclang` (for `rquickjs` iOS bindgen), and Rust iOS targets:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
```

From the repository root, build the Rust XCFramework and generate `ios/YTMusic.xcodeproj`:

```sh
./ios/build-rust.sh        # add --release for a smaller release binary
cd ios
xcodegen generate
```

### Running on an iPhone
1. Copy `ios/Config/Local.xcconfig.example` to `ios/Config/Signing.xcconfig` and set `DEVELOPMENT_TEAM = <YOUR_TEAM_ID>` (or pick your team in Xcode › Signing & Capabilities).
2. Open `ios/YTMusic.xcodeproj` in Xcode, select your iPhone, and press Run (or build via `xcodebuild ... -allowProvisioningUpdates` and install with `xcrun devicectl device install app`).
3. On a free Apple Developer account, sideloaded builds expire every 7 days and you must trust your developer profile in **Settings › General › VPN & Device Management**.

### Notes & Caveats
- **Simulator slice:** `aarch64-apple-ios-sim` only (requires an Apple silicon Mac).
- **Live Activities:** the `YTMusicWidgets` extension (`cc.tomar.ytm-rs.widgets`) shares the same `Signing.xcconfig` team; Xcode must be signed into your Apple ID once to provision the extension bundle ID.
- **CarPlay entitlement:** CarPlay on a physical head unit requires Apple's `com.apple.developer.carplay-audio` entitlement and a paid Apple Developer account. It is intentionally omitted from the default signing config so free-team builds stay green.
- **Loopback proxy security:** playback URLs use ephemeral `127.0.0.1` ports and random per-stream tokens valid only while `YtmCore` is alive (no cookies in URLs). `NSAllowsLocalNetworking` is enabled in `Info.plist`.
- **Live Activity unit tests (no simulator needed):**
  ```sh
  xcrun swiftc ios/Shared/ActivityPlaybackTiming.swift ios/Tests/ActivityPlaybackTimingTests.swift -o /tmp/ytmusic-activity-tests
  /tmp/ytmusic-activity-tests
  ```
