import SwiftUI

struct SearchView: View {
    var openPlayer: () -> Void = {}
    @Environment(AppState.self) private var state
    @Environment(PlayerManager.self) private var player
    @State private var query = ""
    @State private var suggestions: [String] = []
    @State private var results: FfiSearchResults?
    @State private var error: String?
    @State private var loading = false
    @State private var searchTask: Task<Void, Never>?
    @FocusState private var focused: Bool
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                if loading { ProgressView().frame(maxWidth: .infinity) }
                if let error { ErrorNotice(message: error) }
                if let results {
                    if !results.tracks.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            Text("Songs").font(.title2.bold())
                            TrackList(tracks: results.tracks)
                        }.padding(.horizontal)
                    }
                    CardShelf(title: "Albums", cards: results.albums)
                    CardShelf(title: "Artists", cards: results.artists)
                    CardShelf(title: "Playlists", cards: results.playlists)
                    if !results.videos.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            Text("Videos").font(.title2.bold())
                            TrackList(tracks: results.videos)
                        }.padding(.horizontal)
                    }
                } else if query.isEmpty {
                    ContentUnavailableView("Search Music", systemImage: "magnifyingglass", description: Text("Find songs, albums, artists, and playlists."))
                }
                if focused && !suggestions.isEmpty {
                    VStack(alignment: .leading) {
                        ForEach(suggestions, id: \.self) { suggestion in
                            Button(suggestion) { query = suggestion; search() }
                                .frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 6)
                        }
                    }.padding(.horizontal)
                }
            }.padding(.vertical)
        }
        .navigationTitle("Search")
        .safeAreaInset(edge: .bottom, spacing: 8) {
            VStack(spacing: 8) {
                HStack(spacing: 10) {
                    Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                    TextField("Songs, albums, artists, playlists", text: $query)
                        .focused($focused).submitLabel(.search).onSubmit { search() }
                        .autocorrectionDisabled()
                    if !query.isEmpty {
                        Button { query = ""; results = nil; searchTask?.cancel(); loading = false } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                        }.accessibilityLabel("Clear search")
                    }
                }
                .padding(.horizontal, 14).padding(.vertical, 11)
                .glassSurface(in: Capsule())
                .shadow(color: .black.opacity(0.14), radius: 10, y: 3)
                .padding(.horizontal, 16)
                .padding(.bottom, player.currentTrack == nil ? 8 : 0)

                if let track = player.currentTrack {
                    MiniPlayerBar(track: track, open: openPlayer)
                }
            }
        }
        .task(id: query) {
            let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { suggestions = []; return }
            do {
                try await Task.sleep(for: .milliseconds(300))
                let values = try await state.service.suggest(query: text)
                if !Task.isCancelled { suggestions = values }
            } catch { if !Task.isCancelled { suggestions = [] } }
        }
    }
    private func search() {
        let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        focused = false; suggestions = []
        searchTask?.cancel()
        loading = true; error = nil
        searchTask = Task {
            do {
                let value = try await state.service.search(query: text)
                guard !Task.isCancelled else { return }
                results = value; loading = false
            } catch {
                guard !Task.isCancelled else { return }
                self.error = error.localizedDescription; loading = false
            }
        }
    }
}
