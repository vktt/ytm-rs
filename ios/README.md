# Rust bridge

Run `./ios/build-rust.sh` from the repository root (or pass `--release`). The script
requires Xcode, the `aarch64-apple-ios` and `aarch64-apple-ios-sim` Rust targets,
and libclang for QuickJS's generated iOS bindings. It builds for iOS 15 by default;
set `IPHONEOS_DEPLOYMENT_TARGET` to use a different minimum. The package is standalone:
its lockfile is `crates/ytm-ffi/Cargo.lock`.

Add `Frameworks/YtmFfi.xcframework` and `Generated/ytm_ffi.swift` to the Swift app
target. The generated module map is included in each XCFramework slice. The app must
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
