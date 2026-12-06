import SwiftUI

struct CollectionDetailView: View {
    let id: String
    let isAlbum: Bool
    @Environment(AppState.self) private var state
    @Environment(PlayerManager.self) private var player
    @State private var collection: FfiCollection?
    @State private var error: String?
    var body: some View {
        ScrollView {
            if let collection {
                VStack(spacing: 18) {
                    ArtworkImage(url: collection.thumbs.last?.url, size: 220)
                    Text(collection.title).font(.title.bold()).multilineTextAlignment(.center)
                    Text(collection.subtitle).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    HStack {
                        Button { player.play(tracks: collection.tracks) } label: { Label("Play", systemImage: "play.fill") }
                        Button { player.play(tracks: collection.tracks.shuffled()) } label: { Label("Shuffle", systemImage: "shuffle") }
                    }.buttonStyle(.borderedProminent).disabled(collection.tracks.isEmpty)
                    if let description = collection.description, !description.isEmpty {
                        Text(description).font(.subheadline).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    TrackList(tracks: collection.tracks)
                }.padding()
            } else if let error { ErrorNotice(message: error) }
            else { ProgressView().padding() }
        }
        .navigationTitle(isAlbum ? "Album" : "Playlist")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: id) {
            do { collection = try await (isAlbum ? state.service.album(id: id) : state.service.playlist(id: id)) }
            catch { self.error = error.localizedDescription }
        }
    }
}
