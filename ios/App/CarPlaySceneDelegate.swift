import CarPlay
import UIKit

@MainActor
final class CarPlaySceneDelegate: UIResponder, CPTemplateApplicationSceneDelegate, CPTabBarTemplateDelegate {
    private let state = AppState.shared
    private var interfaceController: CPInterfaceController?
    private var tabBar: CPTabBarTemplate?
    private var downloadsTemplate: CPListTemplate?
    private var libraryTemplate: CPListTemplate?
    private var nowPlayingTab: CPListTemplate?
    private var downloadsTask: Task<Void, Never>?
    private var libraryTask: Task<Void, Never>?

    func templateApplicationScene(_ templateApplicationScene: CPTemplateApplicationScene,
                                  didConnect interfaceController: CPInterfaceController) {
        self.interfaceController = interfaceController
        let downloads = CPListTemplate(title: "Downloads", sections: [])
        downloads.tabImage = UIImage(systemName: "arrow.down.circle")
        downloads.emptyViewTitleVariants = ["Loading Downloads"]
        let library = CPListTemplate(title: "Library", sections: [])
        library.tabImage = UIImage(systemName: "music.note.list")
        library.emptyViewTitleVariants = ["Loading Library"]
        // Audio apps may only use list/grid templates as tab roots.
        let showNowPlaying = CPListItem(text: "Show Now Playing", detailText: nil)
        showNowPlaying.handler = { [weak self] _, completion in
            self?.showNowPlaying()
            completion()
        }
        let nowPlaying = CPListTemplate(title: "Now Playing", sections: [CPListSection(items: [showNowPlaying])])
        nowPlaying.tabTitle = "Now Playing"
        nowPlaying.tabImage = UIImage(systemName: "play.circle")
        let tabs = CPTabBarTemplate(templates: [downloads, library, nowPlaying])
        tabs.delegate = self
        downloadsTemplate = downloads
        libraryTemplate = library
        nowPlayingTab = nowPlaying
        tabBar = tabs
        interfaceController.setRootTemplate(tabs, animated: false) { _, error in
            if let error { NSLog("CarPlay root template: %@", error.localizedDescription) }
        }
        refreshDownloads()
        refreshLibrary()
    }

    func templateApplicationScene(_ templateApplicationScene: CPTemplateApplicationScene,
                                  didDisconnectInterfaceController interfaceController: CPInterfaceController) {
        downloadsTask?.cancel()
        libraryTask?.cancel()
        self.interfaceController = nil
        tabBar = nil
        downloadsTemplate = nil
        libraryTemplate = nil
        nowPlayingTab = nil
    }

    func tabBarTemplate(_ tabBarTemplate: CPTabBarTemplate, didSelect selectedTemplate: CPTemplate) {
        if selectedTemplate === downloadsTemplate { refreshDownloads() }
        if selectedTemplate === libraryTemplate { refreshLibrary() }
        if selectedTemplate === nowPlayingTab { showNowPlaying() }
    }

    private func showNowPlaying() {
        guard let interfaceController, interfaceController.topTemplate !== CPNowPlayingTemplate.shared else { return }
        interfaceController.pushTemplate(CPNowPlayingTemplate.shared, animated: true) { _, error in
            if let error { NSLog("CarPlay Now Playing: %@", error.localizedDescription) }
        }
    }

    private func refreshDownloads() {
        guard let template = downloadsTemplate else { return }
        downloadsTask?.cancel()
        downloadsTask = Task { [weak self] in
            guard let self else { return }
            do {
                let entries = try await state.service.listDownloads()
                guard !Task.isCancelled, self.downloadsTemplate === template else { return }
                // Never offer a missing file here: PlayerManager would otherwise resolve a stream.
                let tracks = entries.filter { FileManager.default.fileExists(atPath: $0.filePath) }.map(\.track)
                template.emptyViewTitleVariants = ["No Downloads"]
                template.emptyViewSubtitleVariants = ["Download songs on your iPhone to listen offline."]
                template.updateSections(tracks.isEmpty ? [] : [CPListSection(items: trackItems(tracks, offlineOnly: true))])
            } catch {
                guard !Task.isCancelled, self.downloadsTemplate === template else { return }
                template.emptyViewTitleVariants = ["Downloads Unavailable"]
                template.emptyViewSubtitleVariants = [error.localizedDescription]
                template.updateSections([])
            }
        }
    }

    private func refreshLibrary() {
        guard let template = libraryTemplate else { return }
        libraryTask?.cancel()
        libraryTask = Task { [weak self] in
            guard let self else { return }
            do {
                guard try await state.service.isSignedIn() else {
                    guard !Task.isCancelled, self.libraryTemplate === template else { return }
                    template.emptyViewTitleVariants = ["Sign In on Your iPhone"]
                    template.updateSections([])
                    return
                }
                let library = try await state.service.library()
                guard !Task.isCancelled, self.libraryTemplate === template else { return }
                let history = CPListItem(text: "History", detailText: nil)
                history.handler = { [weak self] _, completion in
                    self?.showTracks(title: "History") { try await self?.state.service.history() ?? [] }
                    completion()
                }
                let playlists = library.playlists.compactMap { card -> CPListItem? in
                    guard case let .playlist(id) = card.target else { return nil }
                    let item = CPListItem(text: card.title, detailText: card.subtitle)
                    item.handler = { [weak self] _, completion in
                        self?.showTracks(title: card.title) { try await self?.state.service.playlist(id: id).tracks ?? [] }
                        completion()
                    }
                    return item
                }
                var sections = [CPListSection(items: [history])]
                if !playlists.isEmpty { sections.append(CPListSection(items: playlists, header: "Playlists", sectionIndexTitle: nil)) }
                template.updateSections(sections)
            } catch {
                guard !Task.isCancelled, self.libraryTemplate === template else { return }
                template.emptyViewTitleVariants = ["Library Unavailable"]
                template.emptyViewSubtitleVariants = [error.localizedDescription]
                template.updateSections([])
            }
        }
    }

    private func showTracks(title: String, load: @escaping () async throws -> [FfiTrack]) {
        let template = CPListTemplate(title: title, sections: [])
        template.emptyViewTitleVariants = ["Loading"]
        interfaceController?.pushTemplate(template, animated: true) { _, error in
            if let error { NSLog("CarPlay track list: %@", error.localizedDescription) }
        }
        Task { [weak self, weak template] in
            guard let self, let template else { return }
            do {
                let tracks = try await load()
                template.emptyViewTitleVariants = ["No Songs"]
                template.updateSections(tracks.isEmpty ? [] : [CPListSection(items: self.trackItems(tracks))])
            } catch {
                template.emptyViewTitleVariants = ["Songs Unavailable"]
                template.emptyViewSubtitleVariants = [error.localizedDescription]
            }
        }
    }

    private func trackItems(_ tracks: [FfiTrack], offlineOnly: Bool = false) -> [CPListItem] {
        tracks.enumerated().map { index, track in
            let item = CPListItem(text: track.title, detailText: track.artists.map(\.name).joined(separator: ", "))
            item.handler = { [weak self] _, completion in
                self?.state.player.play(tracks: tracks, startAt: index, offlineOnly: offlineOnly)
                if let tabs = self?.tabBar, let nowPlaying = self?.nowPlayingTab { tabs.select(nowPlaying) }
                completion()
            }
            return item
        }
    }
}
