import AppIntents

/// The Action button of the Apple Watch Ultra runs it through RecordControl. The first press opens the app and
/// records, the next one sends.
struct RecordIntent: AppIntent {
    static let title: LocalizedStringResource = "Voice Note"
    static let description = IntentDescription("Record a voice note and send it to your server so an agent can start on it.")
    static let supportedModes: IntentModes = .foreground

    @MainActor func perform() async throws -> some IntentResult {
        #if !WIDGETS
        Recorder.shared.started == nil ? PhoneLink.shared?.start() : PhoneLink.shared?.finish()
        #endif
        return .result()
    }
}

#if !WIDGETS
/// For Siri. Settings > Action Button > Shortcut lists only shortcuts from the Shortcuts app.
struct WatchShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: RecordIntent(), phrases: ["Record a voice note in \(.applicationName)"],
                    shortTitle: "Voice Note", systemImageName: "mic.fill")
    }
}
#endif
