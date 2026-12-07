import Foundation

struct ActivityPlaybackTimingTests {
    private let anchor = Date(timeIntervalSince1970: 1_000)

    func testPlayingAdvancesWithoutPeriodicUpdates() {
        let timing = ActivityPlaybackTiming(elapsed: 20, duration: 100, isPlaying: true, updatedAt: anchor)
        precondition(timing.predictedElapsed(at: anchor.addingTimeInterval(10)) == 30)
        precondition(!timing.needsCorrection(elapsed: 30, at: anchor.addingTimeInterval(10)))
        precondition(timing.needsCorrection(elapsed: 60, at: anchor.addingTimeInterval(10)))
        precondition(timing.timerInterval == anchor.addingTimeInterval(-20)...anchor.addingTimeInterval(80))
    }

    func testPausedTimeStaysStillAndDetectsSeek() {
        let timing = ActivityPlaybackTiming(elapsed: 20, duration: 100, isPlaying: false, updatedAt: anchor)
        precondition(timing.predictedElapsed(at: anchor.addingTimeInterval(30)) == 20)
        precondition(!timing.needsCorrection(elapsed: 20, at: anchor.addingTimeInterval(30)))
        precondition(timing.needsCorrection(elapsed: 25, at: anchor.addingTimeInterval(30)))
    }

    func testMissingDurationAndOutOfBoundsPosition() {
        precondition(ActivityPlaybackTiming(elapsed: 0, duration: 0, isPlaying: true, updatedAt: anchor).timerInterval == nil)
        let timing = ActivityPlaybackTiming(elapsed: 150, duration: 100, isPlaying: true, updatedAt: anchor)
        precondition(timing.timerInterval == anchor.addingTimeInterval(-100)...anchor)
        precondition(timing.predictedElapsed(at: anchor.addingTimeInterval(-1)) == 150)
    }
}

@main
struct TestRunner {
    static func main() {
        let tests = ActivityPlaybackTimingTests()
        tests.testPlayingAdvancesWithoutPeriodicUpdates()
        tests.testPausedTimeStaysStillAndDetectsSeek()
        tests.testMissingDurationAndOutOfBoundsPosition()
        print("Activity playback timing tests passed")
    }
}
