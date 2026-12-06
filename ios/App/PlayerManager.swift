import AVFoundation
import MediaPlayer
import Observation
import UIKit

@MainActor @Observable
final class PlayerManager {
    enum RepeatMode { case off, all, one }

    let service: YtmService
    private let player = AVPlayer()
    private var timeObserver: Any?
    private var observers: [NSObjectProtocol] = []
    private var loadTask: Task<Void, Never>?
    private var lyricsTask: Task<Void, Never>?
    private var artworkTask: Task<Void, Never>?
    private var radioTask: Task<Void, Never>?
    private var generation = UUID()
    private var artwork: MPMediaItemArtwork?
    private var resumeAfterInterruption = false
    private var wantsPlayback = false
    private var itemObservation: NSKeyValueObservation?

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
                guard let self else { return }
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
    }

    func play(tracks: [FfiTrack], startAt: Int = 0) {
        guard tracks.indices.contains(startAt) else { return }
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
        else if autoplay { fetchRadio() }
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
        let bounded = max(0, min(seconds, duration > 0 ? duration : seconds))
        currentTime = bounded
        player.seek(to: CMTime(seconds: bounded, preferredTimescale: 600))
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
        do { try AVAudioSession.sharedInstance().setActive(true); player.play(); isPlaying = true; updateNowPlaying() }
        catch { wantsPlayback = false; isPlaying = false; errorMessage = error.localizedDescription; updateNowPlaying() }
    }

    func stop() {
        loadTask?.cancel(); lyricsTask?.cancel(); artworkTask?.cancel(); radioTask?.cancel()
        generation = UUID(); loadTask = nil; radioTask = nil; itemObservation = nil
        pause(); player.replaceCurrentItem(with: nil)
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
                let result = try await service.lyrics(track: track)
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
        loadTask?.cancel(); lyricsTask?.cancel(); artworkTask?.cancel(); radioTask?.cancel()
        radioTask = nil; itemObservation = nil
        generation = UUID()
        let token = generation
        player.pause(); player.replaceCurrentItem(with: nil)
        wantsPlayback = true; isPlaying = true; currentTime = 0; duration = Double(track.duration ?? 0)
        lyrics = nil; lyricsLoading = false; lyricsError = nil; liked = false; artwork = nil; errorMessage = nil
        updateNowPlaying()
        if let urlString = track.thumbs.last?.url, let url = URL(string: urlString) {
            artworkTask = Task {
                guard let (data, _) = try? await URLSession.shared.data(from: url),
                      !Task.isCancelled, token == generation, let image = UIImage(data: data) else { return }
                artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
                updateNowPlaying()
            }
        }
        loadTask = Task { [self] in
            do {
                let stream = try await service.resolveStream(videoId: track.id)
                guard !Task.isCancelled, token == generation else { return }
                loadTask = nil
                guard let url = URL(string: stream.url), url.host == "127.0.0.1" || url.host == "localhost" else {
                    pause(); errorMessage = "The playback URL is invalid."; return
                }
                duration = Double(stream.durationMs) / 1000
                let item = AVPlayerItem(url: url)
                itemObservation = item.observe(\.status, options: [.new]) { [weak self] item, _ in
                    guard item.status == .failed else { return }
                    let message = item.error?.localizedDescription ?? "The stream could not be played."
                    Task { @MainActor in
                        guard let self, token == self.generation else { return }
                        self.pause(); self.player.replaceCurrentItem(with: nil); self.errorMessage = message
                    }
                }
                player.replaceCurrentItem(with: item)
                if wantsPlayback { resume() } else { updateNowPlaying() }
            } catch { if !Task.isCancelled && token == generation { loadTask = nil; pause(); errorMessage = error.localizedDescription } }
        }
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
