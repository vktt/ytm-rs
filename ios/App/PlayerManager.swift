import AVFoundation
import MediaPlayer
import Observation
import UIKit

@MainActor @Observable
final class PlayerManager {
    enum RepeatMode { case off, all, one }

    let service: YtmService
    private let player = AVPlayer()
    private let liveActivity = LiveActivityController()
    private var timeObserver: Any?
    private var observers: [NSObjectProtocol] = []
    private var loadTask: Task<Void, Never>?
    private var lyricsTask: Task<Void, Never>?
    private var artworkTask: Task<Void, Never>?
    private var radioTask: Task<Void, Never>?
    private var stallTask: Task<Void, Never>?
    private var generation = UUID()
    private var artwork: MPMediaItemArtwork?
    private var streamURL: String?
    private var resumeAfterInterruption = false
    private var wantsPlayback = false
    private var offlineQueue = false
    private var itemObservation: NSKeyValueObservation?
    private var recoveryAttempted = false
    private var resolving = false
    private var pendingSeek: UUID?

    private(set) var queue: [FfiTrack] = []
    private(set) var currentIndex = 0
    private(set) var isPlaying = false
    private(set) var currentTime: Double = 0
    private(set) var duration: Double = 0
    private(set) var isShuffle = false
    private(set) var repeatMode: RepeatMode = .off
    var autoplay = true
    private(set) var lyrics: FfiLyrics?
    private(set) var lyricsLoading = false
    private(set) var lyricsError: String?
    private(set) var liked = false
    var errorMessage: String?

    var currentTrack: FfiTrack? { queue.indices.contains(currentIndex) ? queue[currentIndex] : nil }
    var playbackID: UUID { generation }
    var activeLyricIndex: Int? {
        guard let lyrics, lyrics.sync != .none else { return nil }
        return lyrics.lines.lastIndex { Double($0.startMs) / 1000 <= currentTime }
    }

    init(service: YtmService) {
        self.service = service
        do { try AVAudioSession.sharedInstance().setCategory(.playback, mode: .default) }
        catch { errorMessage = error.localizedDescription }
        timeObserver = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.5, preferredTimescale: 600), queue: .main) { [weak self] time in
            Task { @MainActor in
                guard let self, self.player.currentItem != nil, !self.resolving, self.pendingSeek == nil else { return }
                self.currentTime = time.seconds.isFinite ? max(0, time.seconds) : 0
                let seconds = self.player.currentItem?.duration.seconds ?? 0
                if seconds.isFinite && seconds > 0 { self.duration = seconds }
                self.updateNowPlaying()
            }
        }
        let center = NotificationCenter.default
        observers.append(center.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: nil, queue: .main) { [weak self] notification in
            Task { @MainActor in
                guard let self, notification.object as? AVPlayerItem === self.player.currentItem else { return }
                self.itemEnded()
            }
        })
        observers.append(center.addObserver(forName: .AVPlayerItemFailedToPlayToEndTime, object: nil, queue: .main) { [weak self] notification in
            Task { @MainActor in
                guard let self, let item = notification.object as? AVPlayerItem, item === self.player.currentItem else { return }
                self.recover(item: item, message: item.error?.localizedDescription ?? "The stream stopped unexpectedly.")
            }
        })
        observers.append(center.addObserver(forName: .AVPlayerItemPlaybackStalled, object: nil, queue: .main) { [weak self] notification in
            Task { @MainActor in
                guard let self, let item = notification.object as? AVPlayerItem, item === self.player.currentItem else { return }
                self.stallTask?.cancel()
                let position = self.currentTime
                self.stallTask = Task { [weak self, weak item] in
                    try? await Task.sleep(for: .seconds(15))
                    guard !Task.isCancelled, let self, let item, item === self.player.currentItem,
                          self.wantsPlayback, self.currentTime <= position + 0.5 else { return }
                    self.recover(item: item, message: "Playback stalled. Please try playing the track again.")
                }
            }
        })
        observers.append(center.addObserver(forName: AVAudioSession.interruptionNotification, object: AVAudioSession.sharedInstance(), queue: .main) { [weak self] notification in
            let type = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            let options = notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
            Task { @MainActor in self?.interruption(type: type, options: options) }
        })
        observers.append(center.addObserver(forName: AVAudioSession.routeChangeNotification, object: AVAudioSession.sharedInstance(), queue: .main) { [weak self] notification in
            let reason = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
            Task { @MainActor in
                if reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue { self?.pause() }
            }
        })
        configureRemoteCommands()
        liveActivity.sync(track: nil, isPlaying: false, elapsed: 0, duration: 0, service: service)
    }

    func play(tracks: [FfiTrack], startAt: Int = 0, offlineOnly: Bool = false) {
        guard tracks.indices.contains(startAt) else { return }
        offlineQueue = offlineOnly
        queue = tracks
        currentIndex = startAt
        if isShuffle { shuffleUpcoming() }
        loadCurrent()
    }

    func playNext(_ track: FfiTrack) {
        if queue.isEmpty { play(tracks: [track]) } else { queue.insert(track, at: min(currentIndex + 1, queue.count)) }
    }
    func appendToQueue(_ track: FfiTrack) {
        if queue.isEmpty { play(tracks: [track]) } else { queue.append(track) }
    }

    func next() {
        guard currentTrack != nil else { return }
        if currentIndex + 1 < queue.count { currentIndex += 1; loadCurrent() }
        else if repeatMode == .all && !queue.isEmpty { currentIndex = 0; loadCurrent() }
        else if autoplay && !offlineQueue { fetchRadio() }
        else { pause() }
    }

    func previous() {
        guard currentTrack != nil else { return }
        if currentTime > 3 { seek(to: 0) }
        else if currentIndex > 0 { currentIndex -= 1; loadCurrent() }
        else { seek(to: 0) }
    }

    func seek(to seconds: Double) {
        guard seconds.isFinite else { return }
        stallTask?.cancel()
        let bounded = max(0, min(seconds, duration > 0 ? duration : seconds))
        currentTime = bounded
        player.currentItem?.cancelPendingSeeks()
        if !resolving, player.currentItem != nil {
            let token = UUID(); pendingSeek = token
            let tolerance = CMTime(seconds: 0.5, preferredTimescale: 600)
            player.seek(to: CMTime(seconds: bounded, preferredTimescale: 600), toleranceBefore: tolerance, toleranceAfter: tolerance) { [weak self] _ in
                Task { @MainActor in
                    guard let self, self.pendingSeek == token else { return }
                    self.pendingSeek = nil
                }
            }
        } else { pendingSeek = nil }
        updateNowPlaying()
    }

    func toggleShuffle() {
        isShuffle.toggle()
        if isShuffle { shuffleUpcoming() }
    }

    private func shuffleUpcoming() {
        let start = min(currentIndex + 1, queue.count)
        let remaining = Array(queue[start...]).shuffled()
        queue.replaceSubrange(start..., with: remaining)
    }

    func cycleRepeat() {
        switch repeatMode { case .off: repeatMode = .all; case .all: repeatMode = .one; case .one: repeatMode = .off }
    }

    func togglePlayback() { isPlaying ? pause() : resume() }
    func pause() { wantsPlayback = false; player.pause(); isPlaying = false; updateNowPlaying() }
    func resume() {
        wantsPlayback = true
        isPlaying = true
        guard player.currentItem != nil else {
            if loadTask == nil, currentTrack != nil { loadCurrent() } else { updateNowPlaying() }
            return
        }
        if let item = player.currentItem, item.status == .failed { recover(item: item, message: item.error?.localizedDescription ?? "Playback failed."); return }
        do { try AVAudioSession.sharedInstance().setActive(true); player.play(); isPlaying = true; updateNowPlaying() }
        catch { wantsPlayback = false; isPlaying = false; errorMessage = error.localizedDescription; updateNowPlaying() }
    }

    func stop() {
        loadTask?.cancel(); lyricsTask?.cancel(); artworkTask?.cancel(); radioTask?.cancel(); stallTask?.cancel()
        player.currentItem?.cancelPendingSeeks()
        generation = UUID(); loadTask = nil; radioTask = nil; itemObservation = nil; resolving = false; pendingSeek = nil
        pause(); player.replaceCurrentItem(with: nil); releaseStream()
        queue = []; currentIndex = 0; currentTime = 0; duration = 0; lyrics = nil
        updateNowPlaying()
    }

    func requestLyrics() {
        guard let track = currentTrack, lyrics == nil, !lyricsLoading else { return }
        lyricsLoading = true
        lyricsError = nil
        let token = generation
        lyricsTask = Task {
            do {
                let cached = try? await service.offlineLyrics(videoId: track.id)
                let result: FfiLyrics
                if let cached { result = cached } else { result = try await service.lyrics(track: track) }
                guard token == generation, !Task.isCancelled else { return }
                lyrics = result
            } catch {
                guard token == generation, !Task.isCancelled else { return }
                lyricsError = error.localizedDescription
            }
            if token == generation { lyricsLoading = false }
        }
    }

    func toggleLike() {
        guard let track = currentTrack else { return }
        let desired = !liked
        let token = generation
        Task {
            do { try await service.setLike(videoId: track.id, liked: desired); if token == generation { liked = desired } }
            catch { if token == generation { errorMessage = error.localizedDescription } }
        }
    }

    private func loadCurrent() {
        guard let track = currentTrack else { return }
        loadTask?.cancel(); lyricsTask?.cancel(); artworkTask?.cancel(); radioTask?.cancel(); stallTask?.cancel()
        player.currentItem?.cancelPendingSeeks()
        radioTask = nil; itemObservation = nil; pendingSeek = nil
        generation = UUID()
        let token = generation
        player.pause(); player.replaceCurrentItem(with: nil); releaseStream()
        wantsPlayback = true; isPlaying = true; currentTime = 0; duration = Double(track.duration ?? 0); recoveryAttempted = false
        lyrics = nil; lyricsLoading = false; lyricsError = nil; liked = false; artwork = nil; errorMessage = nil
        updateNowPlaying()
        resolve(track: track, token: token, fallback: false)
    }

    private func recover(item: AVPlayerItem, message: String) {
        guard item === player.currentItem, !resolving else { return }
        guard !recoveryAttempted, let track = currentTrack else {
            pause(); errorMessage = message + " Try playing the track again."; return
        }
        recoveryAttempted = true
        stallTask?.cancel(); item.cancelPendingSeeks(); itemObservation = nil; pendingSeek = nil
        player.pause(); player.replaceCurrentItem(with: nil); releaseStream()
        resolve(track: track, token: generation, fallback: true)
    }

    private func resolve(track: FfiTrack, token: UUID, fallback: Bool) {
        loadTask?.cancel()
        resolving = true
        loadTask = Task { [self] in
            do {
                let saved = fallback && !offlineQueue ? nil : try? await service.downloadedTrack(videoId: track.id)
                let local = saved.flatMap { FileManager.default.fileExists(atPath: $0.filePath) ? $0 : nil }
                if offlineQueue && local == nil { throw NSError(domain: "YTMusic", code: 1, userInfo: [NSLocalizedDescriptionKey: "The downloaded file is unavailable."]) }
                let stream: FfiPlaybackStream?
                if local != nil { stream = nil }
                else { stream = try await (fallback ? service.resolveStreamFallback(videoId: track.id) : service.resolveStream(videoId: track.id)) }
                guard !Task.isCancelled, token == generation else {
                    if let stream { Task.detached { [service] in try? await service.releaseStream(url: stream.url) } }
                    return
                }
                loadTask = nil
                let url: URL
                if let local {
                    url = URL(fileURLWithPath: local.filePath)
                    duration = Double(local.durationMs) / 1000
                    if let path = local.artworkPath, let image = UIImage(contentsOfFile: path) {
                        artworkTask?.cancel()
                        artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
                    }
                } else if let stream, let remote = URL(string: stream.url), remote.host == "127.0.0.1" || remote.host == "localhost" {
                    url = remote
                    duration = Double(stream.durationMs) / 1000
                    streamURL = stream.url
                    loadArtwork(track: track, token: token)
                } else {
                    if let stream { Task.detached { [service] in try? await service.releaseStream(url: stream.url) } }
                    resolving = false; pause(); errorMessage = "The playback URL is invalid."; return
                }
                let item = AVPlayerItem(url: url)
                item.preferredForwardBufferDuration = 30
                itemObservation = item.observe(\.status, options: [.new]) { [weak self] item, _ in
                    guard item.status == .failed else { return }
                    let message = item.error?.localizedDescription ?? "The stream could not be played."
                    Task { @MainActor in
                        guard let self, token == self.generation, item === self.player.currentItem else { return }
                        self.recover(item: item, message: message)
                    }
                }
                player.replaceCurrentItem(with: item)
                let position = currentTime
                resolving = false
                if wantsPlayback { resume() } else { updateNowPlaying() }
                if position > 0 { seek(to: position) }
            } catch { if !Task.isCancelled && token == generation { loadTask = nil; resolving = false; pause(); errorMessage = error.localizedDescription + " Try playing the track again." } }
        }
    }

    private func loadArtwork(track: FfiTrack, token: UUID) {
        guard let urlString = track.thumbs.last?.url, let url = URL(string: urlString) else { return }
        artworkTask?.cancel()
        artworkTask = Task {
            guard let (data, _) = try? await URLSession.shared.data(from: url),
                  !Task.isCancelled, token == generation, let image = UIImage(data: data) else { return }
            artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            updateNowPlaying()
        }
    }

    private func releaseStream() {
        guard let url = streamURL else { return }
        streamURL = nil
        Task.detached { [service] in try? await service.releaseStream(url: url) }
    }

    private func itemEnded() {
        if repeatMode == .one { seek(to: 0); resume() } else { next() }
    }

    private func fetchRadio() {
        guard let track = currentTrack, radioTask == nil else { return }
        let token = generation
        let index = currentIndex
        radioTask = Task {
            do {
                let tracks = try await service.radio(videoId: track.id)
                guard !Task.isCancelled, token == generation else { return }
                radioTask = nil
                // Respect tracks added while the radio request was in flight.
                if currentIndex == index, currentIndex + 1 < queue.count { next(); return }
                let existing = Set(queue.map(\.id))
                let fresh = tracks.filter { !existing.contains($0.id) }
                guard !fresh.isEmpty else { pause(); return }
                queue.append(contentsOf: fresh)
                currentIndex += 1
                loadCurrent()
            } catch {
                guard !Task.isCancelled, token == generation else { return }
                radioTask = nil; pause(); errorMessage = error.localizedDescription
            }
        }
    }

    private func interruption(type: UInt?, options: UInt) {
        if type == AVAudioSession.InterruptionType.began.rawValue {
            resumeAfterInterruption = isPlaying
            pause()
        } else if type == AVAudioSession.InterruptionType.ended.rawValue {
            if resumeAfterInterruption && AVAudioSession.InterruptionOptions(rawValue: options).contains(.shouldResume) { resume() }
            resumeAfterInterruption = false
        }
    }

    private func updateNowPlaying() {
        liveActivity.sync(track: currentTrack, isPlaying: isPlaying, elapsed: currentTime, duration: duration, service: service, offlineOnly: offlineQueue)
        guard let track = currentTrack else { MPNowPlayingInfoCenter.default().nowPlayingInfo = nil; return }
        var info: [String: Any] = [MPMediaItemPropertyTitle: track.title,
                                   MPMediaItemPropertyArtist: track.artists.map(\.name).joined(separator: ", "),
                                   MPMediaItemPropertyPlaybackDuration: duration,
                                   MPNowPlayingInfoPropertyElapsedPlaybackTime: currentTime,
                                   MPNowPlayingInfoPropertyPlaybackRate: isPlaying ? 1.0 : 0.0]
        if let album = track.album?.name { info[MPMediaItemPropertyAlbumTitle] = album }
        if let artwork { info[MPMediaItemPropertyArtwork] = artwork }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    private func configureRemoteCommands() {
        let commands = MPRemoteCommandCenter.shared()
        commands.playCommand.addTarget { [weak self] _ in Task { @MainActor in self?.resume() }; return .success }
        commands.pauseCommand.addTarget { [weak self] _ in Task { @MainActor in self?.pause() }; return .success }
        commands.togglePlayPauseCommand.addTarget { [weak self] _ in Task { @MainActor in self?.togglePlayback() }; return .success }
        commands.nextTrackCommand.addTarget { [weak self] _ in Task { @MainActor in self?.next() }; return .success }
        commands.previousTrackCommand.addTarget { [weak self] _ in Task { @MainActor in self?.previous() }; return .success }
        commands.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            let position = event.positionTime
            Task { @MainActor in self?.seek(to: position) }
            return .success
        }
    }
}
