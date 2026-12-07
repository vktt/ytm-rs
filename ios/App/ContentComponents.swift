import SwiftUI

struct ErrorNotice: View {
    let message: String
    var body: some View {
        Label(message, systemImage: "exclamationmark.triangle")
            .font(.footnote).foregroundStyle(.secondary).padding()
    }
}

struct TrackRow: View {
    let track: FfiTrack
    let action: () -> Void
    @Environment(PlayerManager.self) private var player
    @Environment(DownloadManager.self) private var downloads

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                ArtworkImage(url: downloads.artworkURL(for: track), size: 52)
                VStack(alignment: .leading, spacing: 4) {
                    Text(track.title).font(.body).lineLimit(1)
                    Text(track.artistText).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
                if downloads.activeDownloads.contains(track.id) { ProgressView().controlSize(.small) }
                else if downloads.downloadedIds.contains(track.id) { Image(systemName: "arrow.down.circle.fill").foregroundStyle(.secondary).accessibilityLabel("Downloaded") }
            }.contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") { player.playNext(track) }
            Button("Add to Queue", systemImage: "text.badge.plus") { player.appendToQueue(track) }
            if downloads.downloadedIds.contains(track.id) {
                Button("Remove Download", systemImage: "trash", role: .destructive) { Task { await downloads.delete(videoId: track.id) } }
            } else {
                Button("Download", systemImage: "arrow.down.circle") { Task { await downloads.download(track) } }
                    .disabled(downloads.activeDownloads.contains(track.id))
            }
        }
    }
}

struct TrackList: View {
    let tracks: [FfiTrack]
    @Environment(PlayerManager.self) private var player
    var body: some View {
        LazyVStack(spacing: 12) {
            ForEach(tracks.indices, id: \.self) { index in
                TrackRow(track: tracks[index]) { player.play(tracks: tracks, startAt: index) }
            }
        }
    }
}

struct CardTile: View {
    let card: FfiCard
    @Environment(PlayerManager.self) private var player
    var body: some View {
        Group {
            switch card.target {
            case .song(let track): Button { player.play(tracks: [track]) } label: { content }
            case .album(let id): NavigationLink { CollectionDetailView(id: id, isAlbum: true) } label: { content }
            case .playlist(let id): NavigationLink { CollectionDetailView(id: id, isAlbum: false) } label: { content }
            case .artist(let id): NavigationLink { ArtistDetailView(id: id) } label: { content }
            }
        }.buttonStyle(.plain)
    }
    private var content: some View {
        VStack(alignment: .leading, spacing: 5) {
            ArtworkImage(url: card.thumbs.last?.url, size: 150, round: card.round)
            Text(card.title).font(.subheadline.weight(.semibold)).lineLimit(2)
            Text(card.subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(2)
        }.frame(width: 150, alignment: .topLeading)
    }
}

struct CardShelf: View {
    let title: String
    let cards: [FfiCard]
    var body: some View {
        if !cards.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                Text(title).font(.title2.bold()).padding(.horizontal)
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 14) {
                        ForEach(cards.indices, id: \.self) { CardTile(card: cards[$0]) }
                    }.padding(.horizontal)
                }.scrollIndicators(.hidden)
            }
        }
    }
}

struct ShelfView: View {
    let shelf: FfiShelf
    var body: some View {
        if !shelf.cards.isEmpty { CardShelf(title: shelf.title, cards: shelf.cards) }
        if !shelf.tracks.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                Text(shelf.title).font(.title2.bold())
                TrackList(tracks: shelf.tracks)
            }.padding(.horizontal)
        }
    }
}
