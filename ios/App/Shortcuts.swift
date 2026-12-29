import AppIntents

/// Puts the recording in the Shortcuts app by itself, so he can pick it for Back Tap.
struct DropShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: DropIntent(), phrases: ["Record a voice note in \(.applicationName)"],
                    shortTitle: "Voice Note", systemImageName: "mic.fill")
    }
}
