import ActivityKit
import Foundation

nonisolated struct DropActivity: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        enum Stage: String, Codable { case recording, waiting, sent }
        var stage: Stage
    }

    let started: Date
}
