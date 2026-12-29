import SwiftUI
import WidgetKit

extension Color {
    static let record = Color(red: 0.93, green: 0.26, blue: 0.24)
}

/// A widget that always looks the same.
nonisolated struct Always: TimelineProvider {
    struct Entry: TimelineEntry { let date: Date }
    func placeholder(in _: Context) -> Entry { Entry(date: .now) }
    func getSnapshot(in _: Context, completion: @escaping (Entry) -> Void) { completion(Entry(date: .now)) }
    func getTimeline(in _: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [Entry(date: .now)], policy: .never))
    }
}
