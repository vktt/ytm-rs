import Foundation

struct ActivityPlaybackTiming {
    let elapsed: Double
    let duration: Double
    let isPlaying: Bool
    let updatedAt: Date

    func predictedElapsed(at date: Date) -> Double {
        elapsed + (isPlaying ? max(0, date.timeIntervalSince(updatedAt)) : 0)
    }

    func needsCorrection(elapsed: Double, at date: Date) -> Bool {
        abs(predictedElapsed(at: date) - elapsed) > 2.5
    }

    var timerInterval: ClosedRange<Date>? {
        guard duration > 0 else { return nil }
        let start = updatedAt.addingTimeInterval(-min(max(0, elapsed), duration))
        return start...start.addingTimeInterval(duration)
    }
}
