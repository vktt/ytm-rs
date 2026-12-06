import SwiftUI

struct SearchView: View {
    @Environment(AppState.self) private var state
    @State private var query = ""
    @State private var suggestions: [String] = []
    @State private var results: FfiSearchResults?
    @State private var error: String?
    @State private var loading = false
    @State private var searchTask: Task<Void, Never>?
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
            }.padding(.vertical)
        }
        .navigationTitle("Search")
        .searchable(text: $query, prompt: "Songs, artists, albums")
        .searchSuggestions {
            ForEach(suggestions, id: \.self) { suggestion in
                Text(suggestion).searchCompletion(suggestion)
            }
        }
        .onSubmit(of: .search) { search() }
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
