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
    @ObservationIgnored private var activity: String?
    @ObservationIgnored private var beginning = false
    @ObservationIgnored private var sending = false
    private var recorder: Recorder { .shared }

    init() {
        recorder.interrupted = { [weak self] in Task { await self?.finish() } }
        recorder.forgotten = { [weak self] in Task { await self?.cancel() } }
    }

    func begin() async throws {
        guard recorder.started == nil, !beginning else { return }
        beginning = true
        defer { beginning = false }
        // What became of the last one no longer matters.
        stage = .idle
        await Self.close()
        do {
            do {
                activity = try Activity.request(attributes: DropActivity(started: .now),
                                                content: .init(state: .init(stage: .recording), staleDate: nil)).id
            } catch where UIApplication.shared.applicationState == .active {
                // Only a recording that a control started in the background stops without a Live Activity.
                activity = nil
            }
            try await recorder.start()
        } catch {
            stage = error as? Recorder.Failure == .denied ? .refused : .failed
            await Self.close()
            throw error
        }
    }

    func cancel() async {
        recorder.cancel()
        // An earlier one that is sent by now says nothing about this one.
        if !sending { stage = .idle }
        await Self.close()
    }

    /// From the Live Activity, which can still show a recording that has ended.
    func send() async {
        if recorder.started != nil { await finish() }
    }

    func finish() async {
        let activity = activity
        guard recorder.stop() != nil else { return await cancel() }
        await flush()
        // He may be recording the next one by now.
        await Self.close(activity, with: stage == .sent ? .sent : .waiting)
    }

    /// Also one that an earlier run of the app left.
    @concurrent private nonisolated static func close(_ id: String? = nil, with stage: DropActivity.ContentState.Stage? = nil) async {
        let last = stage.map { ActivityContent(state: DropActivity.ContentState(stage: $0), staleDate: nil) }
        for activity in Activity<DropActivity>.activities where id == nil || activity.id == id {
            await activity.end(last, dismissalPolicy: last == nil ? .immediate : .after(.now + 4))
        }
    }

    /// Sends all that waits, the oldest first.
    func flush() async {
        guard !sending, !Recorder.finished.isEmpty else { return }
        guard let server = AppDelegate.workspace.dropServer else { return stage = .offline }
        sending = true
        let background = UIApplication.shared.beginBackgroundTask()
        defer {
            sending = false
            UIApplication.shared.endBackgroundTask(background)
        }
        stage = .sending
        do {
            // The watch can hand over another one meanwhile, and he can lock the phone.
            while let note = Recorder.finished.first {
                // The key of the terminals needs an unlocked phone. The other one can only hand in notes.
                let key = try (UIApplication.shared.isProtectedDataAvailable ? Identity.terminals : .notes).load()
                try await Self.send(note, to: server, key: key)
                try FileManager.default.removeItem(at: note)
                AppDelegate.workspace.tookNote()
            }
            stage = .sent
        } catch Identity.Failure.keychain(errSecInteractionNotAllowed) {
            stage = .locked
        } catch {
            stage = UIApplication.shared.isProtectedDataAvailable ? .offline : .locked
        }
    }

    private nonisolated struct Drop: Encodable {
        let drop: UUID
        let audio: Carried.Name
    }

    @concurrent private nonisolated static func send(_ note: URL, to server: Server, key: NIOSSHPrivateKey) async throws {
        guard let id = UUID(uuidString: String(note.deletingPathExtension().lastPathComponent.suffix(36))) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let audio = try Data(contentsOf: note)
        var upload = Upload([audio])
        let link = try await Connection.connect(to: server, identity: key, command: "rex-rune-mobile drop")
        defer { link.disconnect() }
        let watch = Task {
            // In the background iOS stops it after about 30 seconds. It goes on from there later.
            while link.heard.duration(to: .now) < .seconds(25) { try await Task.sleep(for: .seconds(1)) }
            link.disconnect()
        }
        defer { watch.cancel() }
        link.read()
        upload.begin().forEach(link.send)
        for try await batch in link.batches {
            for event in batch.events {
                switch event {
                case .got(let file, let size):
                    upload.got(file, size).forEach(link.send)
                    if upload.isDone { link.sendLine(try JSONEncoder().encode(Drop(drop: id, audio: .init(audio))) + [10]) }
                case .dropped(id): return
                default: break
                }
            }
            link.read()
        }
        throw CocoaError(.fileWriteUnknown)
    }

    #if DEBUG && targetEnvironment(simulator)
    func pretend(_ stage: Stage) {
        self.stage = stage
        if stage == .sent { AppDelegate.workspace.tookNote() }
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
        guard let name = file.metadata?["name"] as? String else { return }
        // The system deletes its copy as soon as this returns. One that is here already came twice.
        try? FileManager.default.moveItem(at: file.fileURL, to: Recorder.folder.appending(path: name))
        // iOS can suspend the app once this returns, so its sending has begun by then.
        DispatchQueue.main.sync {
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
