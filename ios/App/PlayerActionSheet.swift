import SwiftUI
import AVKit

enum ScreenAwakePreference {
    static let key = "keepScreenOn"

    @MainActor static func apply() {
        UIApplication.shared.isIdleTimerDisabled = UserDefaults.standard.bool(forKey: key)
    }
}

struct PlayerActionSheet: View {
    @Environment(PlayerManager.self) private var player
    @Environment(DownloadManager.self) private var downloads
    @Environment(AppState.self) private var state
    @Environment(\.dismiss) private var dismiss
    @AppStorage(ScreenAwakePreference.key) private var keepScreenOn = false
    @State private var playlistTrack: ActionPlaylistTrack?

    private let columns = [GridItem(.flexible()), GridItem(.flexible())]

    var body: some View {
        NavigationStack {
            ScrollView {
                if let track = player.currentTrack {
                    VStack(spacing: 20) {
                        LazyVGrid(columns: columns, spacing: 12) {
                            Button {
                                player.startRadio(from: track)
                                dismiss()
                            } label: {
                                tile("Start Radio", symbol: "dot.radiowaves.left.and.right")
                            }

                            Button { playlistTrack = ActionPlaylistTrack(track: track) } label: {
                                tile("Add to Playlist", symbol: "text.badge.plus")
                            }.disabled(!state.signedIn)

                            Button {
                                Task {
                                    if downloads.downloadedIds.contains(track.id) { await downloads.delete(videoId: track.id) }
                                    else { await downloads.download(track) }
                                }
                            } label: {
                                if downloads.activeDownloads.contains(track.id) {
                                    tile("Downloading", symbol: "arrow.down.circle", showsProgress: true)
                                } else {
                                    tile(downloads.downloadedIds.contains(track.id) ? "Downloaded" : "Download",
                                         symbol: downloads.downloadedIds.contains(track.id) ? "arrow.down.circle.fill" : "arrow.down.circle")
                                }
                            }.disabled(downloads.activeDownloads.contains(track.id))

                            if let url = shareURL(for: track) {
                                ShareLink(item: url) { tile("Share", symbol: "square.and.arrow.up") }
                            }
                        }.buttonStyle(.plain)

                        VStack(spacing: 0) {
                            HStack {
                                Label("Audio Output", systemImage: "airplay.audio")
                                Spacer()
                                ActionRoutePicker().frame(width: 44, height: 44).accessibilityLabel("Audio Output")
                            }
                            Divider()
                            Menu {
                                Button("Off") { player.setSleepTimer(.off) }
                                Button("15 min") { player.setSleepTimer(.minutes(15)) }
                                Button("30 min") { player.setSleepTimer(.minutes(30)) }
                                Button("60 min") { player.setSleepTimer(.minutes(60)) }
                                Button("End of Track") { player.setSleepTimer(.endOfTrack) }
                            } label: {
                                HStack {
                                    Label("Sleep Timer", systemImage: "moon")
                                    Spacer()
                                    Text(sleepTimerLabel).foregroundStyle(.secondary)
                                    Image(systemName: "chevron.up.chevron.down").font(.caption).foregroundStyle(.tertiary)
                                }.frame(minHeight: 48).contentShape(Rectangle())
                            }.buttonStyle(.plain)
                            Divider()
                            Toggle(isOn: $keepScreenOn) { Label("Keep Screen On", systemImage: "sun.max") }
                                .frame(minHeight: 48)
                        }
                        .padding(.horizontal, 16)
                        .glassSurface(in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                    }.padding()
                } else {
                    Text("No track playing").foregroundStyle(.secondary).padding()
                }
            }
            .navigationTitle("More")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .sheet(item: $playlistTrack) { selection in AddToPlaylistSheet(track: selection.track) }
            .onChange(of: keepScreenOn) { _, _ in ScreenAwakePreference.apply() }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }

    private func tile(_ title: String, symbol: String, showsProgress: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if showsProgress { ProgressView().frame(height: 26) }
            else { Image(systemName: symbol).font(.title2).frame(height: 26) }
            Text(title).font(.subheadline.weight(.semibold)).multilineTextAlignment(.leading)
        }
        .frame(maxWidth: .infinity, minHeight: 90, alignment: .leading)
        .padding(16)
        .contentShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        .glassSurface(in: RoundedRectangle(cornerRadius: 20, style: .continuous))
    }

    private var sleepTimerLabel: String {
        switch player.sleepTimer {
        case .off: return "Off"
        case .minutes:
            let seconds = max(0, Int(ceil(player.sleepRemaining)))
            return String(format: "%d:%02d", seconds / 60, seconds % 60)
        case .endOfTrack: return "End of Track"
        }
    }

    private func shareURL(for track: FfiTrack) -> URL? {
        var components = URLComponents(string: "https://music.youtube.com/watch")
        components?.queryItems = [URLQueryItem(name: "v", value: track.id)]
        return components?.url
    }
}

private struct ActionPlaylistTrack: Identifiable {
    let id = UUID()
    let track: FfiTrack
}

private struct ActionRoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView { AVRoutePickerView() }
    func updateUIView(_ view: AVRoutePickerView, context: Context) {}
}
