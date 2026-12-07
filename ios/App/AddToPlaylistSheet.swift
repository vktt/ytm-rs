import SwiftUI

struct AddToPlaylistSheet: View {
    let track: FfiTrack
    @Environment(AppState.self) private var state
    @Environment(\.dismiss) private var dismiss
    @State private var playlists: [PlaylistRow] = []
    @State private var added: Set<String> = []
    @State private var createdIds: Set<String> = []
    @State private var loading = true
    @State private var busy = false
    @State private var error: String?
    @State private var loadError: String?
    @State private var showCreate = false
    @State private var title = ""
    @State private var privacy = PlaylistPrivacy.private

    var body: some View {
        NavigationStack {
            List {
                Button { error = nil; showCreate = true } label: { Label("New Playlist", systemImage: "plus") }
                    .disabled(busy || loading)
                if loading {
                    ProgressView()
                } else if playlists.isEmpty && loadError == nil {
                    Text("No editable playlists yet").foregroundStyle(.secondary)
                }
                if !playlists.isEmpty {
                    ForEach(playlists) { playlist in
                        Button { Task { await add(playlist) } } label: {
                            HStack(spacing: 12) {
                                ArtworkImage(url: playlist.artwork, size: 48)
                                VStack(alignment: .leading) {
                                    Text(playlist.title).foregroundStyle(.primary)
                                    if !playlist.subtitle.isEmpty { Text(playlist.subtitle).font(.caption).foregroundStyle(.secondary) }
                                }
                                Spacer()
                                if added.contains(playlist.id) {
                                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.tint)
                                        .accessibilityLabel("Added")
                                }
                            }
                        }.disabled(busy || added.contains(playlist.id))
                    }
                }
                if let loadError {
                    Text(loadError).foregroundStyle(.secondary)
                    Button("Try Again") { Task { await load() } }.disabled(busy || loading)
                }
                if let error { Text(error).foregroundStyle(.secondary) }
            }
            .navigationTitle("Add to Playlist")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() }.disabled(busy) } }
            .navigationDestination(isPresented: $showCreate) {
                Form {
                    TextField("Title", text: $title)
                    Picker("Privacy", selection: $privacy) {
                        ForEach(PlaylistPrivacy.allCases) { option in Text(option.label).tag(option) }
                    }
                    if let error { Text(error).foregroundStyle(.secondary) }
                    Button("Create and Add") { Task { await create() } }
                        .disabled(busy || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    if busy { ProgressView() }
                }
                .navigationTitle("New Playlist")
                .navigationBarBackButtonHidden(busy)
            }
            .task { await load() }
            .onChange(of: state.authRevision) { _, _ in dismiss() }
            .interactiveDismissDisabled(busy)
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            let cards = try await state.service.userPlaylists()
            guard !Task.isCancelled else { return }
            let loaded = cards.compactMap { card -> PlaylistRow? in
                guard case let .playlist(id) = card.target else { return nil }
                return PlaylistRow(id: id, title: card.title, subtitle: card.subtitle, artwork: card.thumbs.last?.url)
            }
            // Newly created playlists may take a while to appear in the library response.
            let created = playlists.filter { row in createdIds.contains(row.id) && !loaded.contains(where: { $0.id == row.id }) }
            playlists = created + loaded
            loadError = nil
        } catch { if !Task.isCancelled { loadError = error.localizedDescription } }
    }

    private func add(_ playlist: PlaylistRow) async {
        guard !busy && !added.contains(playlist.id) else { return }
        busy = true
        defer { busy = false }
        do {
            try await state.service.addToPlaylist(playlistId: playlist.id, videoId: track.id)
            added.insert(playlist.id)
            error = nil
        } catch { self.error = error.localizedDescription }
    }

    private func create() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let name = title.trimmingCharacters(in: .whitespacesAndNewlines).filter { $0 != "<" && $0 != ">" }
            let id = try await state.service.createPlaylist(title: name, description: "", privacy: privacy.rawValue, videoIds: [track.id])
            playlists.insert(PlaylistRow(id: id, title: name, subtitle: "", artwork: nil), at: 0)
            createdIds.insert(id)
            added.insert(id)
            title = ""
            error = nil
            showCreate = false
        } catch { self.error = error.localizedDescription }
    }
}

private struct PlaylistRow: Identifiable {
    let id: String
    let title: String
    let subtitle: String
    let artwork: String?
}

private enum PlaylistPrivacy: String, CaseIterable, Identifiable {
    case `private` = "PRIVATE", unlisted = "UNLISTED", `public` = "PUBLIC"
    var id: String { rawValue }
    var label: String {
        switch self { case .private: return "Private"; case .unlisted: return "Unlisted"; case .public: return "Public" }
    }
}
