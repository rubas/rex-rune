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
    @ObservationIgnored private var mic: AVAudioRecorder?
    @ObservationIgnored private var meter: Task<Void, Never>?
    @ObservationIgnored private var observer: (any NSObjectProtocol)?

    func start(at url: URL) async throws {
        guard started == nil else { return }
        guard await AVAudioApplication.requestRecordPermission() else { throw Failure.denied }
        let session = AVAudioSession.sharedInstance()
        do {
            // From a control, iOS lets only a session start that leaves other sound alone.
            try session.setCategory(.playAndRecord, options: [.mixWithOthers, .allowBluetoothHFP])
            try session.setActive(true)
            let mic = try AVAudioRecorder(url: url, settings: [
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
        guard let mic else { return }
        mic.updateMeters()
        // Speech lies between about -50 and -10 dB.
        let level = CGFloat((mic.averagePower(forChannel: 0) + 50) / 40)
        levels = (levels + [min(1, max(0.06, level))]).suffix(60)
    }

    /// The finished recording, or nothing if it was only a slip of the finger.
    func stop() -> URL? {
        guard let mic else { return nil }
        let length = mic.currentTime
        mic.stop()
        self.mic = nil
        started = nil
        meter?.cancel()
        observer.map(NotificationCenter.default.removeObserver)
        observer = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        guard length >= 0.5 else {
            try? FileManager.default.removeItem(at: mic.url)
            return nil
        }
        return mic.url
    }

    func cancel() {
        if let url = stop() { try? FileManager.default.removeItem(at: url) }
    }

    #if DEBUG && targetEnvironment(simulator)
    /// Fills the screen for a screenshot, without a microphone.
    func pretend() {
        started = .now.addingTimeInterval(-14)
        levels = (0..<60).map { 0.2 + 0.7 * abs(sin(Double($0) * 0.7) * cos(Double($0) * 0.23)) }
    }
    #endif
}
