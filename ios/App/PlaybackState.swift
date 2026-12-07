import Foundation

// UniFFI records do not conform to Codable; keep the on-disk representation
// separate from the generated bindings so it survives regenerating them.
private struct SavedLink: Codable {
    let name: String
    let id: String?
    init(_ link: FfiLink) { name = link.name; id = link.id }
    var value: FfiLink { FfiLink(name: name, id: id) }
}

private struct SavedThumb: Codable {
    let url: String
    let width: UInt32
    let height: UInt32
    init(_ thumb: FfiThumb) { url = thumb.url; width = thumb.width; height = thumb.height }
    var value: FfiThumb { FfiThumb(url: url, width: width, height: height) }
}

private struct SavedTrack: Codable {
    let id: String
    let title: String
    let artists: [SavedLink]
    let album: SavedLink?
    let duration: UInt32?
    let thumbs: [SavedThumb]
    let trackNumber: UInt16?
    let plays: UInt64?
    let musicVideo: Bool
    let video: Bool
    let explicit: Bool
    let standsFor: String?

    init(_ track: FfiTrack) {
        id = track.id; title = track.title; artists = track.artists.map(SavedLink.init)
        album = track.album.map(SavedLink.init); duration = track.duration; thumbs = track.thumbs.map(SavedThumb.init)
        trackNumber = track.trackNumber; plays = track.plays; musicVideo = track.musicVideo
        video = track.video; explicit = track.explicit; standsFor = track.standsFor
    }
    var value: FfiTrack {
        FfiTrack(id: id, title: title, artists: artists.map(\.value), album: album?.value,
                 duration: duration, thumbs: thumbs.map(\.value), trackNumber: trackNumber,
                 plays: plays, musicVideo: musicVideo, video: video, explicit: explicit, standsFor: standsFor)
    }
}

struct PlaybackState: Codable {
    private let queue: [SavedTrack]
    let currentIndex: Int
    let currentTime: Double
    let shuffle: Bool
    let repeatMode: PlayerManager.RepeatMode
    var tracks: [FfiTrack] { queue.map(\.value) }

    init(queue: [FfiTrack], currentIndex: Int, currentTime: Double, shuffle: Bool, repeatMode: PlayerManager.RepeatMode) {
        self.queue = queue.map(SavedTrack.init); self.currentIndex = currentIndex
        self.currentTime = currentTime; self.shuffle = shuffle; self.repeatMode = repeatMode
    }

    private static var url: URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("ytm-rs", isDirectory: true).appendingPathComponent("playback_state.json")
    }
    static func load() -> PlaybackState? {
        guard let url, let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(PlaybackState.self, from: data)
    }
    func save() throws {
        guard let url = Self.url else { return }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(self).write(to: url, options: .atomic)
    }
}
