import SwiftUI

struct ArtistDetailView: View {
    let id: String
    @Environment(AppState.self) private var state
    @State private var artist: FfiArtistPage?
    @State private var error: String?
    var body: some View {
        ScrollView {
            if let artist {
                VStack(alignment: .leading, spacing: 26) {
                    VStack(spacing: 12) {
                        ArtworkImage(url: artist.banner.last?.url, size: 200, round: true)
                        Text(artist.name).font(.largeTitle.bold()).multilineTextAlignment(.center)
                        if let description = artist.description { Text(description).font(.subheadline).foregroundStyle(.secondary).lineLimit(4) }
                    }.frame(maxWidth: .infinity).padding(.horizontal)
                    if !artist.top.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            Text("Top Songs").font(.title2.bold())
                            TrackList(tracks: artist.top)
                        }.padding(.horizontal)
                    }
                    ForEach(artist.releases.indices, id: \.self) { ShelfView(shelf: artist.releases[$0]) }
                    CardShelf(title: "Similar Artists", cards: artist.similar)
                }.padding(.vertical)
            } else if let error { ErrorNotice(message: error) }
            else { ProgressView().padding() }
        }
        .navigationTitle(artist?.name ?? "Artist")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: id) {
            do { artist = try await state.service.artist(id: id) }
            catch { self.error = error.localizedDescription }
        }
    }
}
