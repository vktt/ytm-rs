import SwiftUI

struct RootTabView: View {
    @Environment(PlayerManager.self) private var player
    @Environment(DownloadManager.self) private var downloads
    @State private var showPlayer = false
    var body: some View {
        TabView {
            NavigationStack { HomeView() }.miniPlayer { showPlayer = true }.tabItem { Label("Home", systemImage: "house") }
            NavigationStack { ExploreView() }.miniPlayer { showPlayer = true }.tabItem { Label("Explore", systemImage: "safari") }
            NavigationStack { SearchView(openPlayer: { showPlayer = true }) }.tabItem { Label("Search", systemImage: "magnifyingglass") }
            NavigationStack { LibraryView() }.miniPlayer { showPlayer = true }.tabItem { Label("Library", systemImage: "books.vertical") }
        }
        .fullScreenCover(isPresented: $showPlayer) { NowPlayingView() }
        .alert("Playback Error", isPresented: Binding(get: { player.errorMessage != nil }, set: { if !$0 { player.errorMessage = nil } })) {
            Button("OK", role: .cancel) { player.errorMessage = nil }
        } message: { Text(player.errorMessage ?? "") }
        .alert("Download Error", isPresented: Binding(get: { downloads.errorMessage != nil }, set: { if !$0 { downloads.errorMessage = nil } })) {
            Button("OK", role: .cancel) { downloads.errorMessage = nil }
        } message: { Text(downloads.errorMessage ?? "") }
    }
}

private struct MiniPlayerInset: ViewModifier {
    @Environment(PlayerManager.self) private var player
    let open: () -> Void
    func body(content: Content) -> some View {
        content.safeAreaInset(edge: .bottom, spacing: 0) {
            if let track = player.currentTrack { MiniPlayerBar(track: track, open: open) }
        }
    }
}

private extension View {
    func miniPlayer(open: @escaping () -> Void) -> some View { modifier(MiniPlayerInset(open: open)) }
}

struct MiniPlayerBar: View {
    let track: FfiTrack
    let open: () -> Void
    @Environment(PlayerManager.self) private var player
    @Environment(DownloadManager.self) private var downloads
    var body: some View {
        HStack(spacing: 12) {
            Button(action: open) {
                HStack(spacing: 10) {
                    ArtworkImage(url: downloads.artworkURL(for: track), size: 44)
                    VStack(alignment: .leading) {
                        Text(track.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                        Text(track.artistText).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }.contentShape(Rectangle())
            }.buttonStyle(.plain)
            Button { UIImpactFeedbackGenerator(style: .light).impactOccurred(); player.toggleLike() } label: { Image(systemName: player.liked ? "heart.fill" : "heart") }
                .accessibilityLabel(player.liked ? "Remove like" : "Like")
            Button { UIImpactFeedbackGenerator(style: .light).impactOccurred(); player.togglePlayback() } label: { Image(systemName: player.isPlaying ? "pause.fill" : "play.fill") }
                .accessibilityLabel(player.isPlaying ? "Pause" : "Play")
            Button { UIImpactFeedbackGenerator(style: .light).impactOccurred(); player.next() } label: { Image(systemName: "forward.end.fill") }.accessibilityLabel("Next")
        }
        .font(.subheadline.weight(.semibold))
        .padding(.horizontal, 14).padding(.vertical, 10)
        .glassSurface(in: RoundedRectangle(cornerRadius: 22, style: .continuous))
        .shadow(color: .black.opacity(0.16), radius: 12, y: 4)
        .padding(.horizontal, 16).padding(.bottom, 8)
        .contentShape(Rectangle())
        .simultaneousGesture(DragGesture(minimumDistance: 25).onEnded { value in
            let x = value.translation.width, y = value.translation.height
            if abs(x) > abs(y), abs(x) > 50 {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                if x < 0 { player.next() } else { player.previousTrack() }
            } else if y < -40, abs(y) > abs(x) { UIImpactFeedbackGenerator(style: .light).impactOccurred(); open() }
        })
    }
}
