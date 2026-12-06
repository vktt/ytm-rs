import SwiftUI
import Observation
import WebKit

@MainActor @Observable
final class AppState {
    let service: YtmService
    let player: PlayerManager
    var signedIn = false
    var account: FfiAccount?
    var authRevision = 0
    var errorMessage: String?

    init() {
        let service = YtmService()
        self.service = service
        self.player = PlayerManager(service: service)
    }

    func refreshAccount() async {
        do {
            signedIn = try await service.isSignedIn()
            account = signedIn ? try await service.accountInfo() : nil
        } catch { errorMessage = error.localizedDescription }
    }

    func signedInSuccessfully() async {
        authRevision += 1
        await refreshAccount()
    }

    func signOut() async {
        do {
            try await service.clearSession()
            player.stop()
            let store = WKWebsiteDataStore.default().httpCookieStore
            for cookie in await store.allCookies() {
                let domain = cookie.domain.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "."))
                if domain == "youtube.com" || domain.hasSuffix(".youtube.com") || domain == "google.com" || domain.hasSuffix(".google.com") {
                    await store.deleteCookie(cookie)
                }
            }
            signedIn = false; account = nil; authRevision += 1
        } catch { errorMessage = error.localizedDescription }
    }
}

@main
struct YTMusicApp: App {
    @State private var state = AppState()
    var body: some Scene {
        WindowGroup {
            RootTabView()
                .environment(state)
                .environment(state.player)
                .task { await state.refreshAccount() }
        }
    }
}
