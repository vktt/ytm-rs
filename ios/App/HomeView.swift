import SwiftUI

struct HomeView: View {
    @Environment(AppState.self) private var state
    @State private var page: FfiHomePage?
    @State private var mood: String?
    @State private var error: String?
    @State private var requestID = UUID()
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                if let page {
                    if !page.chips.isEmpty {
                        ScrollView(.horizontal) {
                            HStack {
                                ForEach(page.chips.indices, id: \.self) { index in
                                    let chip = page.chips[index]
                                    Button(chip.title) { mood = chip.params; Task { await load() } }
                                        .buttonStyle(.borderedProminent)
                                        .tint(chip.selected ? .accentColor : .secondary)
                                }
                            }.padding(.horizontal)
                        }.scrollIndicators(.hidden)
                    }
                    ForEach(page.shelves.indices, id: \.self) { ShelfView(shelf: page.shelves[$0]) }
                } else if error == nil { ProgressView().frame(maxWidth: .infinity).padding() }
                if let error { ErrorNotice(message: error) }
            }.padding(.vertical)
        }
        .navigationTitle("Home")
        .refreshable { await load() }
        .task(id: state.authRevision) { await load() }
    }
    private func load() async {
        let id = UUID(); requestID = id
        do { let result = try await state.service.home(moodParams: mood); if requestID == id { page = result; error = nil } }
        catch { if requestID == id { self.error = error.localizedDescription } }
    }
}
