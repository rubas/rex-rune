import ActivityKit
import NIOSSH
import SwiftUI
import WatchConnectivity

/// What he said and dropped. Each one stays on the phone until the server has confirmed it.
@Observable
final class Drops {
    static let shared = Drops()

    enum Stage { case idle, sending, sent, offline, locked, refused, failed }

    var presented = false
    private(set) var stage = Stage.idle
    private(set) var waiting = 0
    @ObservationIgnored private let folder = URL.applicationSupportDirectory.appending(path: "Drops")
    @ObservationIgnored private var sending = false
    private var recorder: Recorder { .shared }

    init() {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        var folder = folder
        try? folder.setResourceValues(values)
        waiting = files.count
        recorder.interrupted = { [weak self] in Task { await self?.finish() } }
    }

    private var files: [URL] {
        ((try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [])
            .filter { $0.pathExtension == "json" }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
    }

    func begin() async throws {
        guard recorder.started == nil else { return }
        // Without a Live Activity, iOS stops a recording that a control started.
        await Self.close()
        do {
            _ = try Activity.request(attributes: DropActivity(started: .now),
                                     content: .init(state: .init(stage: .recording), staleDate: nil))
            try await recorder.start(at: folder.appending(path: "recording.m4a"))
            stage = .idle
        } catch {
            stage = error as? Recorder.Failure == .denied ? .refused : .failed
            await Self.close()
            throw error
        }
    }

    func cancel() async {
        recorder.cancel()
        await Self.close()
    }

    func finish() async {
        let started = recorder.started ?? .now
        guard let url = recorder.stop() else { return await cancel() }
        keep(url, id: UUID(), at: started)
        await flush()
        await Self.close(with: stage == .sent ? .sent : .waiting)
    }

    /// Also one that an earlier run of the app left.
    @concurrent private nonisolated static func close(with stage: DropActivity.ContentState.Stage? = nil) async {
        let last = stage.map { ActivityContent(state: DropActivity.ContentState(stage: $0), staleDate: nil) }
        for activity in Activity<DropActivity>.activities {
            await activity.end(last, dismissalPolicy: last == nil ? .immediate : .after(.now + 4))
        }
    }

    /// Writes the message as it goes to the server, so that it also survives a crash.
    func keep(_ audio: URL, id: UUID, at date: Date) {
        guard let data = try? Data(contentsOf: audio) else { return }
        let drop = Drop(drop: id, at: date.ISO8601Format(), files: Files(audio: data))
        let name = "\(Int(date.timeIntervalSince1970))-\(id.uuidString).json"
        guard let line = try? JSONEncoder().encode(drop),
              (try? line.write(to: folder.appending(path: name), options: [
                .atomic, .completeFileProtectionUntilFirstUserAuthentication])) != nil else { return }
        try? FileManager.default.removeItem(at: audio)
        waiting = files.count
    }

    /// Sends all that waits, the oldest first.
    func flush() async {
        guard !sending, waiting > 0 else { return }
        guard let server = AppDelegate.workspace.dropServer else { return stage = .offline }
        sending = true
        let background = UIApplication.shared.beginBackgroundTask()
        defer {
            sending = false
            UIApplication.shared.endBackgroundTask(background)
        }
        stage = .sending
        do {
            // The key of the terminals needs an unlocked phone. The other one can only hand in notes.
            let key = try (UIApplication.shared.isProtectedDataAvailable ? Identity.terminals : .notes).load()
            // The watch can hand over another one meanwhile.
            while let file = files.first {
                try await Self.send(Data(contentsOf: file), to: server, key: key)
                try FileManager.default.removeItem(at: file)
                waiting = files.count
            }
            stage = .sent
        } catch Identity.Failure.keychain(errSecInteractionNotAllowed) {
            stage = .locked
        } catch {
            stage = UIApplication.shared.isProtectedDataAvailable ? .offline : .locked
        }
    }

    private nonisolated struct Drop: Codable {
        let drop: UUID
        let at: String
        let files: Files
    }

    @concurrent private nonisolated static func send(_ line: Data, to server: Server, key: NIOSSHPrivateKey) async throws {
        let id = try JSONDecoder().decode(Drop.self, from: line).drop
        let link = try await Connection.connect(to: server, identity: key, command: "rex-rune-mobile drop")
        defer { link.disconnect() }
        let deadline = Task {
            try await Task.sleep(for: .seconds(25))
            link.disconnect()
        }
        defer { deadline.cancel() }
        link.read()
        link.sendLine(line + [10])
        for try await batch in link.batches {
            for case .dropped(id) in batch { return }
            link.read()
        }
        throw CocoaError(.fileWriteUnknown)
    }

    #if DEBUG && targetEnvironment(simulator)
    func pretend(_ stage: Stage, waiting: Int = 0) {
        self.stage = stage
        self.waiting = waiting
    }
    #endif
}

/// Takes the recordings of the watch, also while the app isn't open.
final class WatchLink: NSObject, WCSessionDelegate {
    static let shared = WatchLink()

    func activate() {
        guard WCSession.isSupported() else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    nonisolated func session(_: WCSession, didReceive file: WCSessionFile) {
        // The system deletes its copy as soon as this returns.
        let copy = URL.temporaryDirectory.appending(path: "\(UUID()).m4a")
        guard (try? FileManager.default.moveItem(at: file.fileURL, to: copy)) != nil else { return }
        let id = (file.metadata?["id"] as? String).flatMap(UUID.init) ?? UUID()
        let at = file.metadata?["at"] as? Date ?? .now
        // iOS can suspend the app once this returns, so the note is safe and its sending has begun by then.
        DispatchQueue.main.sync {
            Drops.shared.keep(copy, id: id, at: at)
            let background = UIApplication.shared.beginBackgroundTask()
            Task {
                await Drops.shared.flush()
                UIApplication.shared.endBackgroundTask(background)
            }
        }
    }

    nonisolated func session(_: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: (any Error)?) {}
    nonisolated func sessionDidBecomeInactive(_: WCSession) {}
    nonisolated func sessionDidDeactivate(_ session: WCSession) { session.activate() }
}
