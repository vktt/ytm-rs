import ActivityKit
import Foundation

struct NowPlayingActivityAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        var title: String
        var artist: String
        var artworkURL: String?
        var isPlaying: Bool
        var elapsed: Double
        var duration: Double
        var videoId: String
        // Live Activities cannot access the network or the app's private files.
        var artworkData: Data?
        var updatedAt: Date
    }
}
