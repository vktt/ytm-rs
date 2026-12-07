import Foundation

// UniFFI records are value types composed exclusively of Sendable values. The Rust
// core itself is thread-safe and owns its runtime; calls clone its Arc across FFI.
extension YtmCore: @unchecked Sendable {}
extension FfiAccount: @unchecked Sendable {}
extension FfiChannel: @unchecked Sendable {}
extension FfiLink: @unchecked Sendable {}
extension FfiThumb: @unchecked Sendable {}
extension FfiTrack: @unchecked Sendable {}
extension FfiTarget: @unchecked Sendable {}
extension FfiCard: @unchecked Sendable {}
extension FfiShelf: @unchecked Sendable {}
extension FfiChip: @unchecked Sendable {}
extension FfiHomePage: @unchecked Sendable {}
extension FfiMood: @unchecked Sendable {}
extension FfiMoodGroup: @unchecked Sendable {}
extension FfiExplorePage: @unchecked Sendable {}
extension FfiSearchResults: @unchecked Sendable {}
extension FfiCollection: @unchecked Sendable {}
extension FfiArtistPage: @unchecked Sendable {}
extension FfiLibrary: @unchecked Sendable {}
extension FfiPlaybackStream: @unchecked Sendable {}
extension FfiDownloadedTrack: @unchecked Sendable {}
extension FfiLyricPart: @unchecked Sendable {}
extension FfiLyricLine: @unchecked Sendable {}
extension FfiLyricsSync: @unchecked Sendable {}
extension FfiLyrics: @unchecked Sendable {}

final class YtmService: Sendable {
    private let core: Task<YtmCore, Error>

    init() {
        core = Task.detached(priority: .userInitiated) {
            let support = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            return try YtmCore(dataDir: support.appendingPathComponent("ytm-rs", isDirectory: true).path)
        }
    }

    private func call<T: Sendable>(_ operation: @escaping @Sendable (YtmCore) throws -> T) async throws -> T {
        do {
            let core = try await core.value
            return try await Task.detached(priority: .userInitiated) { try operation(core) }.value
        } catch let error as YtmError {
            switch error { case .Failure(let message): throw ServiceError(message: message) }
        }
    }

    func setSessionCookies(_ header: String) async throws { try await call { try $0.setSessionCookies(cookieHeader: header) } }
    func clearSession() async throws { try await call { try $0.clearSession() } }
    func isSignedIn() async throws -> Bool { try await call { $0.isSignedIn() } }
    func accountInfo() async throws -> FfiAccount? { try await call { try $0.accountInfo() } }
    func channels() async throws -> [FfiChannel] { try await call { try $0.channels() } }
    func switchChannel(pageId: String?) async throws { try await call { try $0.switchChannel(pageId: pageId) } }
    func home(moodParams: String? = nil) async throws -> FfiHomePage { try await call { try $0.home(moodParams: moodParams) } }
    func explore() async throws -> FfiExplorePage { try await call { try $0.explore() } }
    func search(query: String) async throws -> FfiSearchResults { try await call { try $0.search(query: query) } }
    func suggest(query: String) async throws -> [String] { try await call { try $0.suggest(query: query) } }
    func album(id: String) async throws -> FfiCollection { try await call { try $0.album(id: id) } }
    func artist(id: String) async throws -> FfiArtistPage { try await call { try $0.artist(id: id) } }
    func playlist(id: String) async throws -> FfiCollection { try await call { try $0.playlist(id: id) } }
    func library() async throws -> FfiLibrary { try await call { try $0.library() } }
    func userPlaylists() async throws -> [FfiCard] { try await call { try $0.userPlaylists() } }
    func createPlaylist(title: String, description: String, privacy: String, videoIds: [String]) async throws -> String {
        try await call { try $0.createPlaylist(title: title, description: description, privacy: privacy, videoIds: videoIds) }
    }
    func addToPlaylist(playlistId: String, videoId: String) async throws {
        try await call { try $0.addToPlaylist(playlistId: playlistId, videoId: videoId) }
    }
    func removeFromPlaylist(playlistId: String, videoId: String, setVideoId: String) async throws {
        try await call { try $0.removeFromPlaylist(playlistId: playlistId, videoId: videoId, setVideoId: setVideoId) }
    }
    func history() async throws -> [FfiTrack] { try await call { try $0.history() } }
    func radio(videoId: String) async throws -> [FfiTrack] { try await call { try $0.radio(videoId: videoId) } }
    func resolveStream(videoId: String) async throws -> FfiPlaybackStream { try await call { try $0.resolveStream(videoId: videoId) } }
    func resolveStreamFallback(videoId: String) async throws -> FfiPlaybackStream { try await call { try $0.resolveStreamFallback(videoId: videoId) } }
    func releaseStream(url: String) async throws { try await call { $0.releaseStream(url: url) } }
    func downloadTrack(track: FfiTrack) async throws -> FfiDownloadedTrack { try await call { try $0.downloadTrack(track: track) } }
    func listDownloads() async throws -> [FfiDownloadedTrack] { try await call { try $0.listDownloads() } }
    func downloadedTrack(videoId: String) async throws -> FfiDownloadedTrack? { try await call { try $0.downloadedTrack(videoId: videoId) } }
    func deleteDownload(videoId: String) async throws { try await call { try $0.deleteDownload(videoId: videoId) } }
    func offlineLyrics(videoId: String) async throws -> FfiLyrics? { try await call { try $0.offlineLyrics(videoId: videoId) } }
    func lyrics(track: FfiTrack) async throws -> FfiLyrics { try await call { try $0.lyrics(track: track) } }
    func setLike(videoId: String, liked: Bool) async throws { try await call { try $0.setLike(videoId: videoId, liked: liked) } }
}

private struct ServiceError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}
