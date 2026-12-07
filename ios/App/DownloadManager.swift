import Foundation
import Observation

@MainActor @Observable
final class DownloadManager {
    private let service: YtmService
    private var loadRevision = 0
    private(set) var downloads: [FfiDownloadedTrack] = []
    private(set) var downloadedIds: Set<String> = []
    private(set) var activeDownloads: Set<String> = []
    var errorMessage: String?
    var totalStorageBytes: UInt64 { downloads.reduce(0) { $0 &+ $1.sizeBytes } }

    init(service: YtmService) { self.service = service }

    func load() async {
        loadRevision += 1
        let revision = loadRevision
        do {
            let entries = try await service.listDownloads()
            guard revision == loadRevision else { return }
            downloads = entries
            downloadedIds = Set(entries.map { $0.track.id })
        } catch { if revision == loadRevision { errorMessage = error.localizedDescription } }
    }

    func download(_ track: FfiTrack) async {
        guard !downloadedIds.contains(track.id), activeDownloads.insert(track.id).inserted else { return }
        defer { activeDownloads.remove(track.id) }
        do { _ = try await service.downloadTrack(track: track); await load() }
        catch { errorMessage = error.localizedDescription }
    }

    func downloadAll(_ tracks: [FfiTrack]) async {
        for track in tracks {
            if Task.isCancelled { break }
            await download(track)
        }
    }

    func delete(videoId: String) async {
        guard !activeDownloads.contains(videoId) else { return }
        do { try await service.deleteDownload(videoId: videoId); await load() }
        catch { errorMessage = error.localizedDescription }
    }

    func artworkURL(for track: FfiTrack) -> String? {
        if let path = downloads.first(where: { $0.track.id == track.id })?.artworkPath,
           FileManager.default.fileExists(atPath: path) {
            return URL(fileURLWithPath: path).absoluteString
        }
        return track.artworkURL
    }
}
