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
    @State private var showActions = false
    @State private var palette = ArtworkPalette.fallback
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
                                if let format = player.playbackFormat {
                                    Text(format).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                                        .padding(.horizontal, 8).padding(.vertical, 3)
                                        .background(.white.opacity(0.1), in: Capsule())
                                }
                            }
                            Spacer()
                            Button { haptic(); player.toggleLike() } label: { Image(systemName: player.liked ? "heart.fill" : "heart") }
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
                            Button { haptic(); player.previous() } label: { Image(systemName: "backward.end.fill") }.accessibilityLabel("Previous")
                            Button { haptic(); player.togglePlayback() } label: { Image(systemName: player.isPlaying ? "pause.circle.fill" : "play.circle.fill").font(.system(size: 60)) }
                                .accessibilityLabel(player.isPlaying ? "Pause" : "Play")
                            Button { haptic(); player.next() } label: { Image(systemName: "forward.end.fill") }.accessibilityLabel("Next")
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
                                    haptic()
                                    Task {
                                        if downloads.downloadedIds.contains(track.id) { await downloads.delete(videoId: track.id) }
                                        else { await downloads.download(track) }
                                    }
                                } label: { Image(systemName: downloads.downloadedIds.contains(track.id) ? "arrow.down.circle.fill" : "arrow.down.circle").font(.title2).frame(width: 44, height: 44) }
                                    .accessibilityLabel(downloads.downloadedIds.contains(track.id) ? "Remove Download" : "Download")
                            }
                            sleepTimerMenu
                        }
                        if player.queue.indices.contains(player.currentIndex + 1) {
                            let next = player.queue[player.currentIndex + 1]
                            Button { haptic(); player.next() } label: {
                                HStack(spacing: 8) {
                                    Text("UP NEXT").font(.caption2.bold()).foregroundStyle(.secondary)
                                    Text("\(next.title) · \(next.artistText)").font(.subheadline).lineLimit(1)
                                    Spacer(minLength: 0)
                                    Image(systemName: "forward.end.fill").font(.caption)
                                }.padding(12).contentShape(Rectangle())
                            }.buttonStyle(.plain)
                                .glassSurface(in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                                .accessibilityLabel("Play up next: \(next.title), \(next.artistText)")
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
            .background {
                LinearGradient(colors: palette, startPoint: .topLeading, endPoint: .bottomTrailing)
                    .blur(radius: 70).overlay(.black.opacity(0.65)).ignoresSafeArea()
            }
            .preferredColorScheme(.dark)
            .navigationTitle("Now Playing")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .primaryAction) { Button("More", systemImage: "ellipsis.circle") { showActions = true } }
            }
            .task(id: "\(section)-\(player.playbackID)") {
                if section == 1 { player.requestLyrics() }
            }
            .onChange(of: player.playbackID) { _, _ in scrubbing = false }
            .sheet(item: $playlistSelection) { selection in AddToPlaylistSheet(track: selection.track) }
            .sheet(isPresented: $showActions) { PlayerActionSheet() }
            .task(id: player.currentTrack.map { downloads.artworkURL(for: $0) }) {
                let address = player.currentTrack.flatMap { downloads.artworkURL(for: $0) }
                guard let address, let url = URL(string: address) else { palette = ArtworkPalette.fallback; return }
                let data: Data?
                if url.isFileURL { data = try? Data(contentsOf: url) }
                else { data = try? await URLSession.shared.data(from: url).0 }
                guard !Task.isCancelled else { return }
                let colors = data.flatMap(UIImage.init(data:)).map(ArtworkPalette.colors) ?? ArtworkPalette.fallback
                withAnimation(.easeInOut(duration: 1)) { palette = colors }
            }
        }
    }
    private func haptic() { UIImpactFeedbackGenerator(style: .light).impactOccurred() }

    private var sleepTimerMenu: some View {
        Menu {
            Button("Off") { player.setSleepTimer(.off) }
            Button("15 min") { player.setSleepTimer(.minutes(15)) }
            Button("30 min") { player.setSleepTimer(.minutes(30)) }
            Button("60 min") { player.setSleepTimer(.minutes(60)) }
            Button("End of Track") { player.setSleepTimer(.endOfTrack) }
        } label: {
            VStack(spacing: 2) {
                Image(systemName: player.sleepTimer == .off ? "moon" : "moon.fill").font(.title2)
                if case .minutes = player.sleepTimer { Text(formatTime(ceil(player.sleepRemaining))).font(.caption2.monospacedDigit()) }
                else if player.sleepTimer == .endOfTrack { Text("End of Track").font(.caption2) }
            }.frame(minWidth: 44, minHeight: 44)
        }.accessibilityLabel("Sleep Timer")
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
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 18) {
                            ForEach(lyrics.lines.indices, id: \.self) { index in
                                let line = lyrics.lines[index]
                                let active = player.activeLyricIndex == index
                                let text = line.text.isEmpty && line.instrumental ? "♪" : line.text
                                if lyrics.sync == .none {
                                    Text(text).font(.body).frame(maxWidth: .infinity, alignment: .leading)
                                } else {
                                    Button { player.seek(to: Double(line.startMs) / 1000) } label: {
                                        Text(text).font(active ? .title3.bold() : .body)
                                            .foregroundStyle(active ? Color.white : Color.white.opacity(0.55))
                                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                                    }.buttonStyle(.plain).id(index)
                                }
                            }
                        }.padding(.vertical, lyrics.sync == .none ? 0 : 160)
                    }
                    .frame(height: 360)
                    .onAppear { if let index = player.activeLyricIndex { proxy.scrollTo(index, anchor: .center) } }
                    .onChange(of: player.activeLyricIndex) { _, index in
                        if let index { withAnimation(.easeInOut(duration: 0.4)) { proxy.scrollTo(index, anchor: .center) } }
                    }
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
