import AppIntents

/// The button that starts a recording and, pressed again, sends it: on the Action button, in
/// Control Center, on the Lock Screen and in the Live Activity. The system runs it in the app's own
/// process because it is a LiveActivityIntent.
struct DropIntent: AudioRecordingIntent, LiveActivityIntent {
    static let title: LocalizedStringResource = "Voice Note"
    static let description = IntentDescription("Record a voice note and send it to your server so an agent can start on it.")
    static let supportedModes: IntentModes = [.background, .foreground(.dynamic)]

    @MainActor func perform() async throws -> some IntentResult {
        #if !WIDGETS
        if Recorder.shared.started != nil {
            await Drops.shared.finish()
        } else {
            do {
                try await Drops.shared.begin()
            } catch {
                // iOS asks for the microphone only on the screen, and can refuse it in the background.
                try await continueInForeground(alwaysConfirm: false)
                Drops.shared.presented = true
                try await Drops.shared.begin()
            }
        }
        #endif
        return .result()
    }
}

/// Only sends. The Live Activity shows the recording until the server has it, and another tap then mustn't start a new one.
struct SendIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Send"
    static let isDiscoverable = false

    @MainActor func perform() async throws -> some IntentResult {
        #if !WIDGETS
        await Drops.shared.send()
        #endif
        return .result()
    }
}
