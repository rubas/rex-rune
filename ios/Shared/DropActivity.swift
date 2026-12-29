import ActivityKit
import Foundation

nonisolated struct DropActivity: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        enum Stage: String, Codable { case recording, waiting, sent }
        var stage: Stage
    }

    /// What a tap on the Live Activity opens while it records. iOS lets no button into the small Dynamic Island.
    static let send = URL(string: "rex-rune-send://")!

    let started: Date
}
