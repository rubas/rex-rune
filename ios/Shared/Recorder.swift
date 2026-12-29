import AVFAudio
import Observation

/// Records one drop at a time, on the iPhone and on the watch.
@Observable
final class Recorder {
    static let shared = Recorder()

    enum Failure: Error { case denied, failed }

    private(set) var started: Date?
    /// How loud he spoke, newest last, from 0 to 1.
    private(set) var levels: [CGFloat] = []
    /// Gets each recording that ended because of a call or another app.
    @ObservationIgnored var interrupted: (() -> Void)?
    /// Says that a recording went on for so long that it got discarded.
    @ObservationIgnored var forgotten: (() -> Void)?
    @ObservationIgnored private var mic: AVAudioRecorder?
    @ObservationIgnored private var meter: Task<Void, Never>?
    @ObservationIgnored private var observer: (any NSObjectProtocol)?

    /// The recording under way. A finished one has a name of its own.
    private static let unfinished = "recording.m4a"

    /// Keeps the recordings of this device out of its backups.
    nonisolated static let folder: URL = {
        var folder = URL.applicationSupportDirectory.appending(path: "Drops")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        return folder
    }()

    /// The finished recordings, the oldest first.
    static var finished: [URL] {
        ((try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [])
            .filter { $0.pathExtension == "m4a" && $0.lastPathComponent != unfinished }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
    }

    func start() async throws {
        guard await AVAudioApplication.requestRecordPermission() else { throw Failure.denied }
        guard started == nil else { return }
        let session = AVAudioSession.sharedInstance()
        do {
            // From a control, iOS lets only a session start that leaves other sound alone.
            try session.setCategory(.playAndRecord, options: [.mixWithOthers, .allowBluetoothHFP])
            #if os(watchOS)
            // Or he'd feel nothing when he starts it with the Action button without looking.
            try session.setAllowHapticsAndSystemSoundsDuringRecording(true)
            #endif
            try session.setActive(true)
            let mic = try AVAudioRecorder(url: Self.folder.appending(path: Self.unfinished), settings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 24000,
                AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 32000
            ])
            mic.isMeteringEnabled = true
            guard mic.record() else { throw Failure.failed }
            self.mic = mic
        } catch {
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
            throw error
        }
        started = .now
        levels = []
        meter = Task { [weak self] in
            while !Task.isCancelled {
                self?.measure()
                try? await Task.sleep(for: .milliseconds(70))
            }
        }
        observer = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.interrupted?() }
            }
    }

    private func measure() {
        guard let mic, let started else { return }
        // Nobody talks to an agent for that long. He pressed the button by accident or forgot it, so nothing goes out.
        if started.timeIntervalSinceNow < -15 * 60 {
            cancel()
            forgotten?()
            return
        }
        mic.updateMeters()
        // Speech lies between about -50 and -10 dB.
        let level = CGFloat((mic.averagePower(forChannel: 0) + 50) / 40)
        levels = (levels + [min(1, max(0.06, level))]).suffix(60)
    }

    /// The finished recording, or nothing if it was only a slip of the finger.
    func stop(discarding: Bool = false) -> URL? {
        guard let mic, let started else { return nil }
        // After an interruption the recorder itself says 0.
        let length = -started.timeIntervalSinceNow
        // Sorted by name, the oldest comes first. The server knows a note by its id.
        let name = "\(Int(started.timeIntervalSince1970))-\(UUID().uuidString).m4a"
        let url = Self.folder.appending(path: name)
        mic.stop()
        self.mic = nil
        self.started = nil
        meter?.cancel()
        observer.map(NotificationCenter.default.removeObserver)
        observer = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        guard length >= 0.5, !discarding else {
            try? FileManager.default.removeItem(at: mic.url)
            return nil
        }
        do { try FileManager.default.moveItem(at: mic.url, to: url) } catch { return nil }
        return url
    }

    func cancel() { _ = stop(discarding: true) }

    #if DEBUG && targetEnvironment(simulator)
    /// Fills the screen for a screenshot, without a microphone.
    func pretend() {
        started = .now.addingTimeInterval(-14)
        levels = (0..<60).map { 0.2 + 0.7 * abs(sin(Double($0) * 0.7) * cos(Double($0) * 0.23)) }
    }
    #endif
}
