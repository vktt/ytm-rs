import ActivityKit
import UIKit

@MainActor
final class LiveActivityController {
    private typealias State = NowPlayingActivityAttributes.ContentState
    private var activity: Activity<NowPlayingActivityAttributes>?
    private var desired: State?
    private var revision = 0
    private var worker: Task<Void, Never>?
    private var artworkTask: Task<Void, Never>?
    private var dismissedVideoID: String?
    private var trackID: String?
    private var artworkOfflineOnly = false
    private var initialized = false

    func sync(track: FfiTrack?, isPlaying: Bool, elapsed: Double, duration: Double, service: YtmService, offlineOnly: Bool = false) {
        guard let track else {
            artworkTask?.cancel()
            trackID = nil
            if desired != nil || !initialized {
                desired = nil
                initialized = true
                schedule()
            }
            return
        }

        let now = Date()
        let elapsed = elapsed.isFinite ? max(0, elapsed) : 0
        let duration = duration.isFinite ? max(0, duration) : 0
        let changedTrack = trackID != track.id
        let changedArtworkPolicy = artworkOfflineOnly != offlineOnly
        trackID = track.id
        artworkOfflineOnly = offlineOnly
        let needsCorrection = desired.map {
            ActivityPlaybackTiming(elapsed: $0.elapsed, duration: $0.duration, isPlaying: $0.isPlaying, updatedAt: $0.updatedAt)
                .needsCorrection(elapsed: elapsed, at: now)
        } ?? false
        let title = bounded(track.title, bytes: 256)
        let artist = bounded(track.artists.map(\.name).joined(separator: ", "), bytes: 256)
        let artworkURL = track.artworkURL.map { bounded($0, bytes: 384) }
        if changedTrack || desired?.isPlaying != isPlaying || desired?.title != title || desired?.artist != artist ||
            desired?.artworkURL != artworkURL || abs((desired?.duration ?? 0) - duration) > 1 || needsCorrection {
            desired = State(title: title, artist: artist, artworkURL: artworkURL, isPlaying: isPlaying,
                            elapsed: elapsed, duration: duration, videoId: bounded(track.id, bytes: 128),
                            artworkData: changedTrack ? nil : desired?.artworkData, updatedAt: now)
            initialized = true
            schedule()
        }
        if changedTrack || changedArtworkPolicy {
            if changedTrack { dismissedVideoID = nil }
            loadArtwork(track: track, service: service, offlineOnly: offlineOnly)
        }
    }

    private func schedule() {
        revision += 1
        guard worker == nil else { return }
        worker = Task {
            // Serialize ActivityKit operations, coalescing any changes made while awaiting them.
            repeat {
                let currentRevision = revision
                let state = desired
                await apply(state)
                if currentRevision == revision { break }
            } while !Task.isCancelled
            worker = nil
        }
    }

    private func apply(_ state: State?) async {
        let existing = Activity<NowPlayingActivityAttributes>.activities
        if activity == nil { activity = existing.first }
        for extra in existing where extra.id != activity?.id {
            await extra.end(nil, dismissalPolicy: .immediate)
        }
        guard let state else {
            if let activity { await activity.end(nil, dismissalPolicy: .immediate) }
            activity = nil
            dismissedVideoID = nil
            return
        }
        if let activity, activity.activityState != .active && activity.activityState != .stale {
            dismissedVideoID = activity.content.state.videoId
            self.activity = nil
        }
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        var contentState = state
        // Keep the entire encoded state comfortably below ActivityKit's 4 KB limit.
        if (try? JSONEncoder().encode(contentState).count) ?? 0 > 3500 { contentState.artworkData = nil }
        let content = ActivityContent(state: contentState, staleDate: nil)
        if let activity {
            await activity.update(content)
        } else if dismissedVideoID != state.videoId {
            activity = try? Activity.request(attributes: NowPlayingActivityAttributes(), content: content, pushType: nil)
        }
    }

    private func loadArtwork(track: FfiTrack, service: YtmService, offlineOnly: Bool) {
        artworkTask?.cancel()
        artworkTask = Task {
            let saved = try? await service.downloadedTrack(videoId: track.id)
            var image = saved?.artworkPath.flatMap { UIImage(contentsOfFile: $0) }
            if image == nil, !offlineOnly, let urlString = track.artworkURL, let url = URL(string: urlString),
               let (data, _) = try? await URLSession.shared.data(from: url), !Task.isCancelled {
                image = UIImage(data: data)
            }
            guard !Task.isCancelled, trackID == track.id, let image,
                  let data = thumbnail(image) else { return }
            desired?.artworkData = data
            schedule()
        }
    }

    private func bounded(_ value: String, bytes: Int) -> String {
        let printable = String(value.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) })
        return String(decoding: printable.utf8.prefix(bytes), as: UTF8.self)
    }

    private func thumbnail(_ image: UIImage) -> Data? {
        let size = CGSize(width: 40, height: 40)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let small = UIGraphicsImageRenderer(size: size, format: format).image { _ in image.draw(in: CGRect(origin: .zero, size: size)) }
        for quality in [0.5, 0.3, 0.15] {
            if let data = small.jpegData(compressionQuality: quality), data.count <= 1200 { return data }
        }
        return nil
    }
}
