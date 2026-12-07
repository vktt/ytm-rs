import SwiftUI
import Observation

enum SwipeAction: String, CaseIterable, Identifiable {
    case playNext, addToQueue, toggleLike, toggleDownload, off

    var id: String { rawValue }
    var title: String {
        switch self {
        case .playNext: return "Play Next"
        case .addToQueue: return "Add to Queue"
        case .toggleLike: return "Toggle Like"
        case .toggleDownload: return "Toggle Download"
        case .off: return "Off"
        }
    }
    var symbol: String {
        switch self {
        case .playNext: return "text.line.first.and.arrowtriangle.forward"
        case .addToQueue: return "text.badge.plus"
        case .toggleLike: return "heart"
        case .toggleDownload: return "arrow.down.circle"
        case .off: return "hand.raised"
        }
    }
    var color: Color {
        switch self {
        case .playNext: return .orange
        case .addToQueue: return .blue
        case .toggleLike: return .pink
        case .toggleDownload: return .green
        case .off: return .secondary
        }
    }
}

@MainActor @Observable
final class SwipePreferences {
    private let defaults: UserDefaults
    var swipeRight: SwipeAction { didSet { defaults.set(swipeRight.rawValue, forKey: "swipeRight") } }
    var swipeLeft: SwipeAction { didSet { defaults.set(swipeLeft.rawValue, forKey: "swipeLeft") } }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        swipeRight = defaults.string(forKey: "swipeRight").flatMap(SwipeAction.init(rawValue:)) ?? .playNext
        swipeLeft = defaults.string(forKey: "swipeLeft").flatMap(SwipeAction.init(rawValue:)) ?? .addToQueue
    }
}
