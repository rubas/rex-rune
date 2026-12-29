import SwiftUI
import WatchConnectivity
import WatchKit

@main
struct RexRuneWatch: App {
    @WKApplicationDelegateAdaptor(PhoneLink.self) private var link

    var body: some Scene {
        WindowGroup { WatchScreen(link: link).onOpenURL { _ in link.start() } }
    }
}

/// Hands each recording to the iPhone. The system delivers it later if the phone is away.
@Observable
final class PhoneLink: NSObject, WKApplicationDelegate, WCSessionDelegate {
    private(set) static var shared: PhoneLink?
    private(set) var handed = false
    private(set) var refused = false

    func applicationDidFinishLaunching() {
        Self.shared = self
        #if DEBUG && targetEnvironment(simulator)
        if CommandLine.arguments.contains("-recording") { Recorder.shared.pretend() }
        #endif
        WCSession.default.delegate = self
        WCSession.default.activate()
        Recorder.shared.interrupted = { [weak self] in self?.finish() }
    }

    func start() {
        guard Recorder.shared.started == nil else { return }
        handed = false
        Task {
            do {
                try await Recorder.shared.start(at: .documentsDirectory.appending(path: "\(UUID()).m4a"))
                refused = false
                WKInterfaceDevice.current().play(.start)
            } catch { refused = true }
        }
    }

    func finish() {
        let started = Recorder.shared.started ?? .now
        guard let url = Recorder.shared.stop() else { return }
        WCSession.default.transferFile(url, metadata: ["id": UUID().uuidString, "at": started])
        handed = true
        WKInterfaceDevice.current().play(.success)
    }

    nonisolated func session(_: WCSession, didFinish transfer: WCSessionFileTransfer, error: (any Error)?) {
        if error == nil { try? FileManager.default.removeItem(at: transfer.file.fileURL) }
    }

    nonisolated func session(_: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: (any Error)?) {}
}

struct WatchScreen: View {
    let link: PhoneLink
    private let recorder = Recorder.shared

    var body: some View {
        let recording = recorder.started != nil
        VStack(spacing: 6) {
            Button { recording ? link.finish() : link.start() } label: {
                ZStack {
                    Circle().fill(Color.record.opacity(0.25))
                        .scaleEffect(recording ? 1 + 0.12 * (recorder.levels.last ?? 0) : 1)
                    Circle().fill(Color.record).padding(9)
                    Image(systemName: recording ? "arrow.up" : "mic.fill")
                        .font(.system(size: 46, weight: .semibold))
                }
                .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(recording ? DropText.send : DropText.name)
            Group {
                if let started = recorder.started { Text(started, style: .timer).monospacedDigit() }
                else if link.refused { Text(DropText.refused) }
                else if link.handed { Text(DropText.handed) }
                else { Text(DropText.idle) }
            }
            .font(.footnote.weight(.medium))
            .lineLimit(1)
            .minimumScaleFactor(0.8)
        }
        .toolbar {
            if recording {
                ToolbarItem(placement: .cancellationAction) {
                    Button(DropText.discard, systemImage: "xmark") { recorder.cancel() }
                }
            }
        }
    }
}
