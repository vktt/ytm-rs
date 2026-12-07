import ActivityKit
import SwiftUI
import WidgetKit

struct YTMusicLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: NowPlayingActivityAttributes.self) { context in
            HStack(spacing: 12) {
                ActivityArtwork(state: context.state, size: 54)
                VStack(alignment: .leading, spacing: 5) {
                    ActivityTitle(state: context.state)
                    ActivityProgress(state: context.state)
                }
                Image(systemName: context.state.isPlaying ? "play.fill" : "pause.fill")
                    .accessibilityLabel(context.state.isPlaying ? "Playing" : "Paused")
            }
            .padding()
            .foregroundStyle(.white)
            .activityBackgroundTint(.black.opacity(0.85))
            .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    ActivityArtwork(state: context.state, size: 48)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Image(systemName: context.state.isPlaying ? "play.fill" : "pause.fill")
                        .accessibilityLabel(context.state.isPlaying ? "Playing" : "Paused")
                }
                DynamicIslandExpandedRegion(.center) {
                    ActivityTitle(state: context.state)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    ActivityProgress(state: context.state)
                }
            } compactLeading: {
                Image(systemName: "music.note")
            } compactTrailing: {
                Image(systemName: context.state.isPlaying ? "play.fill" : "pause.fill")
            } minimal: {
                Image(systemName: context.state.isPlaying ? "music.note" : "pause.fill")
            }
            .keylineTint(.red)
        }
    }
}

private struct ActivityArtwork: View {
    let state: NowPlayingActivityAttributes.ContentState
    let size: CGFloat
    var body: some View {
        Group {
            if let data = state.artworkData, let image = UIImage(data: data) {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                Image(systemName: "music.note").frame(maxWidth: .infinity, maxHeight: .infinity).background(.gray.opacity(0.3))
            }
        }
        .frame(width: size, height: size).clipShape(RoundedRectangle(cornerRadius: 6))
        .accessibilityHidden(true)
    }
}

private struct ActivityTitle: View {
    let state: NowPlayingActivityAttributes.ContentState
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(state.title).font(.headline).lineLimit(1)
            Text(state.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct ActivityProgress: View {
    let state: NowPlayingActivityAttributes.ContentState
    var body: some View {
        if state.duration > 0 {
            if state.isPlaying {
                if let interval = ActivityPlaybackTiming(elapsed: state.elapsed, duration: state.duration,
                                                         isPlaying: true, updatedAt: state.updatedAt).timerInterval {
                    ProgressView(timerInterval: interval, countsDown: false).labelsHidden()
                }
            } else {
                ProgressView(value: min(state.elapsed / state.duration, 1))
            }
        } else {
            ProgressView(value: 0)
        }
    }
}
