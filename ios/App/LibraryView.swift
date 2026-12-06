import SwiftUI

struct LibraryView: View {
    @Environment(AppState.self) private var state
    @State private var library: FfiLibrary?
    @State private var history: [FfiTrack] = []
    @State private var error: String?
    @State private var showSignIn = false
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                HStack {
                    ArtworkImage(url: state.account?.photoUrl, size: 52, round: true)
                    VStack(alignment: .leading) {
                        Text(state.signedIn ? (state.account?.name ?? "Your Account") : "Your Library").font(.headline)
                        Text(state.signedIn ? "Signed in" : "Sign in to see your music").font(.subheadline).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if state.signedIn { Button("Sign Out") { Task { await state.signOut() } } }
                    else { Button("Sign In") { showSignIn = true }.buttonStyle(.borderedProminent) }
                }.padding(.horizontal)
                if let library, state.signedIn {
                    CardShelf(title: "Playlists", cards: library.playlists)
                    CardShelf(title: "Albums", cards: library.albums)
                    CardShelf(title: "Artists", cards: library.artists)
                }
                if state.signedIn && !history.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("History").font(.title2.bold())
                        TrackList(tracks: history)
                    }.padding(.horizontal)
                }
                if let error { ErrorNotice(message: error) }
            }.padding(.vertical)
        }
        .navigationTitle("Library")
        .sheet(isPresented: $showSignIn) { SignInView() }
        .refreshable { await load() }
        .task(id: state.authRevision) { await load() }
        .alert("Account Error", isPresented: Binding(get: { state.errorMessage != nil }, set: { if !$0 { state.errorMessage = nil } })) {
            Button("OK", role: .cancel) { state.errorMessage = nil }
        } message: { Text(state.errorMessage ?? "") }
    }
    private func load() async {
        await state.refreshAccount()
        guard state.signedIn else { library = nil; history = []; error = nil; return }
        do { library = try await state.service.library(); history = try await state.service.history(); error = nil }
        catch { self.error = error.localizedDescription }
    }
}
