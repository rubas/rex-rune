import ActivityKit
import SwiftUI
import WidgetKit

@main
struct RexRuneWidgets: WidgetBundle {
    var body: some Widget {
        RecordControl()
        RecordWidget()
        RecordingActivity()
    }
}

/// For the Action button, Control Center and the two corners of the Lock Screen.
struct RecordControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "dev.rubas.rex-rune.record") {
            ControlWidgetButton(action: DropIntent()) {
                Label(DropText.name, systemImage: "mic.fill")
            }
            .tint(.record)
        }
        .displayName("Voice Note")
    }
}

struct RecordWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "record", provider: Always()) { _ in RecordFace() }
            .configurationDisplayName("Voice Note")
            .supportedFamilies([.systemSmall, .accessoryCircular])
    }
}

private struct RecordFace: View {
    @Environment(\.widgetFamily) private var family

    var body: some View {
        Button(intent: DropIntent()) {
            if family == .accessoryCircular {
                ZStack {
                    AccessoryWidgetBackground()
                    Image(systemName: "mic.fill").font(.title2.weight(.semibold))
                }
            } else {
                Circle().fill(Color.record).overlay {
                    Image(systemName: "mic.fill").font(.system(size: 44, weight: .semibold)).foregroundStyle(.white)
                }
            }
        }
        .buttonStyle(.plain)
        .containerBackground(Color(red: 0.04, green: 0.1, blue: 0.16), for: .widget)
    }
}

struct RecordingActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: DropActivity.self) { context in
            // A tap anywhere on it sends, not only one on the arrow.
            Sends(context: context) {
                HStack(spacing: 14) {
                    Status(context: context).font(.title3.weight(.medium))
                    Spacer()
                    if context.state.stage == .recording { SendArrow(side: 52) }
                }
                .padding(16)
                .contentShape(Rectangle())
            }
            .widgetURL(context.link)
            .activityBackgroundTint(Color(red: 0.04, green: 0.1, blue: 0.16))
            .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Sends(context: context) { Status(context: context).font(.title3).padding(.leading, 6) }
                }
                DynamicIslandExpandedRegion(.trailing) {
                    if context.state.stage == .recording {
                        Sends(context: context) { SendArrow(side: 48) }
                    }
                }
            } compactLeading: {
                Image(systemName: context.symbol).foregroundStyle(Color.record)
            } compactTrailing: {
                if context.state.stage == .recording {
                    Text(context.attributes.started, style: .timer).monospacedDigit().frame(width: 44)
                }
            } minimal: {
                Image(systemName: context.symbol).foregroundStyle(Color.record)
            }
            .widgetURL(context.link)
        }
    }
}

private struct Status: View {
    let context: ActivityViewContext<DropActivity>

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: context.symbol).foregroundStyle(Color.record)
            switch context.state.stage {
            case .recording: Text(context.attributes.started, style: .timer).monospacedDigit()
            case .waiting: Text(DropText.offline)
            case .sent: Text(DropText.sent)
            }
        }
        .foregroundStyle(.white)
    }
}

private struct Sends<Content: View>: View {
    let context: ActivityViewContext<DropActivity>
    @ViewBuilder let content: Content

    var body: some View {
        if context.state.stage == .recording {
            Button(intent: SendIntent()) { content }.buttonStyle(.plain).accessibilityHint(DropText.send)
        } else {
            content
        }
    }
}

private struct SendArrow: View {
    let side: CGFloat

    var body: some View {
        Image(systemName: "arrow.up").font(.title3.weight(.bold)).foregroundStyle(.white)
            .frame(width: side, height: side)
            .background(Color.record, in: .circle)
            .accessibilityLabel(DropText.send)
    }
}

private extension ActivityViewContext<DropActivity> {
    var link: URL? { state.stage == .recording ? DropActivity.send : nil }

    var symbol: String {
        switch state.stage {
        case .recording: "mic.fill"
        case .waiting: "clock.fill"
        case .sent: "checkmark"
        }
    }
}
