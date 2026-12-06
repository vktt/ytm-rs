import SwiftUI

struct ExploreView: View {
    @Environment(AppState.self) private var state
    @State private var page: FfiExplorePage?
    @State private var error: String?
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                if let page {
                    CardShelf(title: "New Releases", cards: page.newReleases)
                    if !page.chartTracks.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            Text("Top Songs").font(.title2.bold())
                            TrackList(tracks: page.chartTracks)
                        }.padding(.horizontal)
                    }
                    CardShelf(title: "Charts", cards: page.chartPlaylists)
                    ForEach(page.moods.indices, id: \.self) { index in
                        VStack(alignment: .leading, spacing: 8) {
                            Text(page.moods[index].title).font(.title2.bold())
                            Text(page.moods[index].moods.map(\.title).joined(separator: " · ")).foregroundStyle(.secondary)
                        }.padding(.horizontal)
                    }
                } else if error == nil { ProgressView().frame(maxWidth: .infinity).padding() }
                if let error { ErrorNotice(message: error) }
            }.padding(.vertical)
        }
        .navigationTitle("Explore")
        .refreshable { await load() }
        .task(id: state.authRevision) { await load() }
    }
    private func load() async {
        do { page = try await state.service.explore(); error = nil }
        catch { self.error = error.localizedDescription }
    }
}
