import SwiftUI
import WatchConnectivity
import WatchKit

@main
struct RexRuneWatch: App {
    @WKApplicationDelegateAdaptor(PhoneLink.self) private var link

    var body: some Scene {
        WindowGroup {
            // The button to discard sits in its bar.
            NavigationStack { WatchScreen(link: link) }.onOpenURL { _ in link.start() }
        }
    }
}

/// Hands each recording to the iPhone. The system delivers it later if the phone is away.
@Observable
final class PhoneLink: NSObject, WKApplicationDelegate, WCSessionDelegate {
    private(set) static var shared: PhoneLink?
    private(set) var handed = false
    /// Why the last recording didn't start or is still here.
    private(set) var problem: String?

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
                try await Recorder.shared.start()
                problem = nil
                WKInterfaceDevice.current().play(.start)
            } catch {
                problem = error as? Recorder.Failure == .denied ? DropText.refused : DropText.failed
            }
        }
    }

    /// His tap. Closes the app, unless the note couldn't go out or he records the next one by now.
    func send() {
        finish()
        Task {
            // The system takes over the transfer and taps the wrist meanwhile. watchOS leaves an app only when it exits.
            try? await Task.sleep(for: .seconds(1))
            if handed, Recorder.shared.started == nil { exit(0) }
        }
    }

    private func finish() {
        guard Recorder.shared.stop() != nil else { return }
        guard handOver() else { return keep() }
        handed = true
        WKInterfaceDevice.current().play(.success)
    }

    private func keep() {
        handed = false
        problem = DropText.kept
        WKInterfaceDevice.current().play(.failure)
    }

    func applicationDidBecomeActive() {
        if !handOver() { WCSession.default.activate() }
    }

    /// Also what an earlier try couldn't deliver. Says no while the session isn't active.
    @discardableResult private func handOver() -> Bool {
        guard WCSession.default.activationState == .activated else { return false }
        let underWay = Set(WCSession.default.outstandingFileTransfers.map(\.file.fileURL.lastPathComponent))
        for note in Recorder.finished where !underWay.contains(note.lastPathComponent) {
            WCSession.default.transferFile(note, metadata: ["name": note.lastPathComponent])
        }
        return true
    }

    nonisolated func session(_: WCSession, didFinish transfer: WCSessionFileTransfer, error: (any Error)?) {
        if error == nil { try? FileManager.default.removeItem(at: transfer.file.fileURL) }
        let failed = error != nil
        Task { @MainActor in
            if failed { keep() } else if problem == DropText.kept, Recorder.finished.isEmpty { problem = nil }
        }
    }

    nonisolated func session(_: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: (any Error)?) {
        Task { @MainActor in handOver() }
    }
}

struct WatchScreen: View {
    let link: PhoneLink
    private let recorder = Recorder.shared

    var body: some View {
        let recording = recorder.started != nil
        VStack(spacing: 6) {
            Button { recording ? link.send() : link.start() } label: {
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
            // As big as the bar leaves it while recording, so it doesn't shrink under his finger.
            .frame(maxWidth: 134, maxHeight: 134)
            .accessibilityLabel(recording ? DropText.send : DropText.name)
            Group {
                if let started = recorder.started { Text(started, style: .timer).monospacedDigit() }
                else if let problem = link.problem { Text(problem) }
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
