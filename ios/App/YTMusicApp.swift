import SwiftUI
import Observation
import WebKit

@MainActor @Observable
final class AppState {
    static let shared = AppState()
    let service: YtmService
    let player: PlayerManager
    let downloads: DownloadManager
    var signedIn = false
    var account: FfiAccount?
    var authRevision = 0
    var errorMessage: String?
    var channels: [FfiChannel] = []

    init() {
        let service = YtmService()
        self.service = service
        self.player = PlayerManager(service: service)
        self.downloads = DownloadManager(service: service)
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
        await refreshChannels()
    }

    func refreshChannels() async {
        do { channels = try await service.channels() }
        catch { errorMessage = error.localizedDescription }
    }

    func switchChannel(_ channel: FfiChannel) async {
        do {
            try await service.switchChannel(pageId: channel.pageId)
            player.clearLikes()
            authRevision += 1
            await refreshAccount()
            await refreshChannels()
        } catch { errorMessage = error.localizedDescription }
    }

    func signOut() async {
        do {
            try await service.clearSession()
            player.stop()
            player.clearLikes()
            let store = WKWebsiteDataStore.default().httpCookieStore
            for cookie in await store.allCookies() {
                let domain = cookie.domain.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "."))
                if domain == "youtube.com" || domain.hasSuffix(".youtube.com") || domain == "google.com" || domain.hasSuffix(".google.com") {
                    await store.deleteCookie(cookie)
                }
            }
            signedIn = false; account = nil; channels = []; authRevision += 1
        } catch { errorMessage = error.localizedDescription }
    }
}

@main
struct YTMusicApp: App {
    @State private var state = AppState.shared
    @State private var swipePreferences = SwipePreferences()
    var body: some Scene {
        WindowGroup {
            RootTabView()
                .environment(state)
                .environment(state.player)
                .environment(state.downloads)
                .environment(swipePreferences)
                .onAppear { ScreenAwakePreference.apply() }
                .task { await state.refreshAccount() }
                .task { await state.downloads.load() }
        }
    }
}
