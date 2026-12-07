# iOS app

From the repository root, build the Rust bridge and generate the Xcode project:

```sh
./ios/build-rust.sh
cd ios
xcodegen generate
```

Open `ios/YTMusic.xcodeproj` in Xcode. For an iPhone, select your device and an Apple
Developer team in Signing & Capabilities, then press Run. Optionally copy
`ios/Config/Local.xcconfig.example` to `ios/Config/Signing.xcconfig` and set your
`DEVELOPMENT_TEAM`. No team is required for unsigned builds. A device may require a
unique bundle identifier and a valid provisioning profile.
The bundled simulator slice is arm64 only, so simulator builds require an Apple silicon Mac.

## CarPlay and Live Activities

The widget extension uses the same optional signing configuration as the app. Live
Activities can be disabled in iOS settings; artwork is reduced to a small thumbnail
because a Live Activity cannot fetch images itself and its state has a size limit.

CarPlay requires Apple's approval for the `com.apple.developer.carplay-audio`
entitlement and an appropriately provisioned paid developer account. It is intentionally
not included in the default signing configuration, so free-team builds still work.
To run CarPlay, request the entitlement from Apple, add it to a separate signing
configuration and provisioning profile, and test with the CarPlay simulator or a head
unit. The Downloads tab reads locally stored downloads and works without a network;
Library playlists and history require a connection and a signed-in account.
The Now Playing tab opens CarPlay's shared Now Playing screen; Apple only permits
list or grid templates as the root of an audio app's tab.

The Live Activity timing checks can run on a Mac without an iOS simulator:

```sh
xcrun swiftc ios/Shared/ActivityPlaybackTiming.swift ios/Tests/ActivityPlaybackTimingTests.swift -o /tmp/ytmusic-activity-tests
/tmp/ytmusic-activity-tests
```

## Rust bridge

Run `./ios/build-rust.sh` from the repository root (or pass `--release`). The script
requires Xcode, the `aarch64-apple-ios` and `aarch64-apple-ios-sim` Rust targets,
and libclang for QuickJS's generated iOS bindings. It builds for iOS 15 by default;
set `IPHONEOS_DEPLOYMENT_TARGET` to use a different minimum. The package is standalone:
its lockfile is `crates/ytm-ffi/Cargo.lock`.

The generated project links `Frameworks/YtmFfi.xcframework` and compiles
`Generated/ytm_ffi.swift`. The generated module map is included in each XCFramework slice. The app must
allow HTTP connections to loopback in App Transport Security (for example with
`NSAllowsLocalNetworking` in `NSAppTransportSecurity`) and must retain `YtmCore` while
playing: destroying it stops the local server. Its synchronous methods may perform
network requests; call them off the main thread. The data directory must be a stable,
app-private path: it also scopes the Keychain session.

Playback URLs contain random capability tokens and are only valid for the lifetime of
the core, or until sign-out. Do not persist or share them. No cookies are written to
the playback URL. The HLS fallback serves a local playlist whose segments are also
proxied. The embedded web player requires Premium for YouTube-hosted web streams;
RSS podcast files are not currently exposed by this bridge.
HLS is selected when AAC resolution fails. A progressive stream that keeps returning
403 after one URL refresh is reported as an error; it is not switched to HLS mid-playback.
