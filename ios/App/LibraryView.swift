import SwiftUI

struct LibraryView: View {
    @Environment(AppState.self) private var state
    @Environment(DownloadManager.self) private var downloads
    @Environment(PlayerManager.self) private var player
    @State private var library: FfiLibrary?
    @State private var history: [FfiTrack] = []
    @State private var error: String?
    @State private var showSignIn = false
    @State private var showChannels = false
    var body: some View {
        List {
                HStack {
                    ArtworkImage(url: state.channels.first(where: { $0.isSelected })?.avatarUrl ?? state.account?.photoUrl, size: 52, round: true)
                    VStack(alignment: .leading) {
                        Text(state.signedIn ? (state.channels.first(where: { $0.isSelected })?.name ?? state.account?.name ?? "Your Account") : "Your Library").font(.headline)
                        Text(state.signedIn ? "Signed in" : "Sign in to see your music").font(.subheadline).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if state.signedIn { Button("Sign Out") { Task { await state.signOut() } } }
                    else { Button("Sign In") { showSignIn = true }.buttonStyle(.borderedProminent) }
                }
                if state.signedIn {
                    Button("Switch account / channel") { Task { await state.refreshChannels(); showChannels = true } }
                }
                Section {
                    if downloads.downloads.isEmpty {
                        Text("No downloaded songs yet").foregroundStyle(.secondary)
                    } else {
                        ForEach(downloads.downloads.indices, id: \.self) { index in
                            let tracks = downloads.downloads.map(\.track)
                            TrackRow(track: tracks[index], usesListSwipeActions: true) { player.play(tracks: tracks, startAt: index) }
                                .swipeActions {
                                    Button("Remove", role: .destructive) { Task { await downloads.delete(videoId: tracks[index].id) } }
                                }
                        }
                    }
                } header: {
                    HStack {
                        Text("Downloads")
                        Spacer()
                        Text(ByteCountFormatter.string(fromByteCount: Int64(clamping: downloads.totalStorageBytes), countStyle: .file))
                    }
                }
                if let library, state.signedIn {
                    CardShelf(title: "Playlists", cards: library.playlists)
                    CardShelf(title: "Albums", cards: library.albums)
                    CardShelf(title: "Artists", cards: library.artists)
                }
                if state.signedIn && !history.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("History").font(.title2.bold())
                        TrackList(tracks: history)
                    }
                }
                if let error { ErrorNotice(message: error) }
        }
        .navigationTitle("Library")
        .sheet(isPresented: $showSignIn) { SignInView() }
        .sheet(isPresented: $showChannels) { ChannelPicker() }
        .refreshable { await load() }
        .task(id: state.authRevision) { await load() }
        .alert("Account Error", isPresented: Binding(get: { state.errorMessage != nil }, set: { if !$0 { state.errorMessage = nil } })) {
            Button("OK", role: .cancel) { state.errorMessage = nil }
        } message: { Text(state.errorMessage ?? "") }
    }
    private func load() async {
        await state.refreshAccount()
        guard state.signedIn else { library = nil; history = []; error = nil; return }
        if state.channels.isEmpty { await state.refreshChannels() }
        library = nil; history = []
        do { let nextLibrary = try await state.service.library(); let nextHistory = try await state.service.history(); guard !Task.isCancelled else { return }; library = nextLibrary; history = nextHistory; error = nil }
        catch { if !Task.isCancelled { self.error = error.localizedDescription } }
    }
}
