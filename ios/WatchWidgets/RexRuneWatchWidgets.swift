import SwiftUI
import WidgetKit

@main
struct RexRuneWatchWidgets: WidgetBundle {
    var body: some Widget { RecordComplication() }
}

/// On the watch face and in the Smart Stack. A tap opens the app, which records at once.
struct RecordComplication: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "record", provider: Always()) { _ in
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: "mic.fill").font(.title2.weight(.semibold)).widgetAccentable()
            }
            .widgetURL(URL(string: "rex-rune-record://"))
            .containerBackground(.clear, for: .widget)
        }
        .configurationDisplayName("Voice Note")
        .supportedFamilies([.accessoryCircular, .accessoryCorner])
    }
}
