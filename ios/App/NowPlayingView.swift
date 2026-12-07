import SwiftUI
import AVKit

struct NowPlayingView: View {
    @Environment(PlayerManager.self) private var player
    @Environment(DownloadManager.self) private var downloads
    @Environment(AppState.self) private var state
    @Environment(\.dismiss) private var dismiss
    @State private var section = 0
    @State private var scrubbing = false
    @State private var scrubTime = 0.0
    @State private var playlistSelection: PlaylistSelection?
    var body: some View {
        NavigationStack {
            ScrollView {
                if let track = player.currentTrack {
                    VStack(spacing: 20) {
                        GeometryReader { geometry in
                            ArtworkImage(url: downloads.artworkURL(for: track), size: min(geometry.size.width, 340))
                                .frame(maxWidth: .infinity)
                        }.frame(height: min(UIScreen.main.bounds.width - 40, 340))
                        HStack {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(track.title).font(.title2.bold()).lineLimit(2)
                                Text(track.artistText).foregroundStyle(.secondary).lineLimit(1)
                            }
                            Spacer()
                            Button { player.toggleLike() } label: { Image(systemName: player.liked ? "heart.fill" : "heart") }
                                .accessibilityLabel(player.liked ? "Remove like" : "Like")
                        }
                        VStack(spacing: 0) {
                            Slider(value: Binding(get: { scrubbing ? scrubTime : min(player.currentTime, max(player.duration, 1)) }, set: { scrubTime = $0 }), in: 0...max(player.duration, 1), onEditingChanged: { editing in
                                if editing { scrubTime = min(player.currentTime, max(player.duration, 1)) }
                                scrubbing = editing
                                if !editing { player.seek(to: scrubTime) }
                            })
                            HStack {
                                Text(formatTime(scrubbing ? scrubTime : player.currentTime))
                                Spacer()
                                Text(formatTime(player.duration))
                            }.font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                        }
                        HStack(spacing: 30) {
                            Button { player.toggleShuffle() } label: { Image(systemName: "shuffle").foregroundStyle(player.isShuffle ? Color.accentColor : .primary) }
                                .accessibilityLabel("Shuffle")
                            Button { player.previous() } label: { Image(systemName: "backward.end.fill") }.accessibilityLabel("Previous")
                            Button { player.togglePlayback() } label: { Image(systemName: player.isPlaying ? "pause.circle.fill" : "play.circle.fill").font(.system(size: 60)) }
                                .accessibilityLabel(player.isPlaying ? "Pause" : "Play")
                            Button { player.next() } label: { Image(systemName: "forward.end.fill") }.accessibilityLabel("Next")
                            Button { player.cycleRepeat() } label: {
                                Image(systemName: player.repeatMode == .one ? "repeat.1" : "repeat")
                                    .foregroundStyle(player.repeatMode == .off ? .primary : Color.accentColor)
                            }.accessibilityLabel("Repeat: \(repeatLabel)")
                        }.font(.title3)
                        HStack(spacing: 24) {
                            AirPlayPicker().frame(width: 44, height: 44).accessibilityLabel("AirPlay")
                            Button { playlistSelection = PlaylistSelection(track: track) } label: {
                                Image(systemName: "text.badge.plus").font(.title2).frame(width: 44, height: 44)
                            }.accessibilityLabel("Add to Playlist").disabled(!state.signedIn)
                            if downloads.activeDownloads.contains(track.id) { ProgressView().frame(width: 44, height: 44) }
                            else {
                                Button {
                                    Task {
                                        if downloads.downloadedIds.contains(track.id) { await downloads.delete(videoId: track.id) }
                                        else { await downloads.download(track) }
                                    }
                                } label: { Image(systemName: downloads.downloadedIds.contains(track.id) ? "arrow.down.circle.fill" : "arrow.down.circle").font(.title2).frame(width: 44, height: 44) }
                                    .accessibilityLabel(downloads.downloadedIds.contains(track.id) ? "Remove Download" : "Download")
                            }
                        }
                        Picker("Details", selection: $section) {
                            Text("Up Next").tag(0)
                            Text("Synced Lyrics").tag(1)
                        }.pickerStyle(.segmented)
                        if section == 0 { queueView }
                        else { lyricsView }
                    }.padding()
                }
            }
            .navigationTitle("Now Playing")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
            .task(id: "\(section)-\(player.playbackID)") {
                if section == 1 { player.requestLyrics() }
            }
            .onChange(of: player.playbackID) { _, _ in scrubbing = false }
            .sheet(item: $playlistSelection) { selection in AddToPlaylistSheet(track: selection.track) }
        }
    }
    private var repeatLabel: String {
        switch player.repeatMode { case .off: return "Off"; case .all: return "All"; case .one: return "One" }
    }
    private var queueView: some View {
        VStack(alignment: .leading, spacing: 12) {
            Toggle("Autoplay", isOn: Binding(get: { player.autoplay }, set: { player.autoplay = $0 }))
            if player.currentIndex + 1 < player.queue.count {
                ForEach((player.currentIndex + 1)..<player.queue.count, id: \.self) { index in
                    TrackRow(track: player.queue[index]) { player.play(tracks: player.queue, startAt: index) }
                }
            } else { Text("Nothing up next").foregroundStyle(.secondary) }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
    private var lyricsView: some View {
        VStack(alignment: .leading, spacing: 14) {
            if player.lyricsLoading { ProgressView() }
            else if let error = player.lyricsError {
                ErrorNotice(message: error)
                Button("Try Again") { player.requestLyrics() }
            } else if let lyrics = player.lyrics, !lyrics.lines.isEmpty {
                if lyrics.sync == .none { Text("Lyrics are not synced").font(.caption).foregroundStyle(.secondary) }
                ForEach(lyrics.lines.indices, id: \.self) { index in
                    Text(lyrics.lines[index].text.isEmpty && lyrics.lines[index].instrumental ? "♪" : lyrics.lines[index].text)
                        .font(.headline)
                        .foregroundStyle(player.activeLyricIndex == index ? Color.primary : Color.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            } else { Text("Lyrics are unavailable").foregroundStyle(.secondary) }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
    private func formatTime(_ seconds: Double) -> String {
        let value = seconds.isFinite ? max(0, Int(seconds)) : 0
        return String(format: "%d:%02d", value / 60, value % 60)
    }
}

private struct PlaylistSelection: Identifiable {
    let id = UUID()
    let track: FfiTrack
}

private struct AirPlayPicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView { AVRoutePickerView() }
    func updateUIView(_ view: AVRoutePickerView, context: Context) {}
}
