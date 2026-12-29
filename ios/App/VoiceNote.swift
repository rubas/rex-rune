import AVFAudio
import SwiftUI

struct VoiceNote: View {
    let workspace: Workspace
    /// Whether what he says could be sent now.
    let ready: Bool
    @Binding var recording: Bool
    let send: (Attachments.Voice) -> Void
    @Environment(\.scenePhase) private var scene
    @State private var recorder: AVAudioRecorder?
    @State private var started = Date.now
    private enum Permission { case idle, requesting, granted }
    @State private var permission = Permission.idle
    @State private var levels: [CGFloat] = []
    /// When the finger came down, and whether that began the recording.
    @State private var pressed: (at: Date, began: Bool)?

    var body: some View {
        HStack(spacing: 8) {
            if recording {
                Button { cancel() } label: {
                    Image(systemName: "xmark")
                        .font(.footnote.weight(.bold))
                        .foregroundStyle(Color.strong)
                        .frame(width: 36, height: 36)
                        .background(Color.raised, in: .circle)
                        .frame(width: 44, height: 44)
                }
                .accessibilityLabel("Cancel recording")
                Circle().fill(.red).frame(width: 9, height: 9)
                Wave(levels: levels)
                if !ready {
                    Image(systemName: "wifi.slash").accessibilityLabel("Waiting for the server")
                }
                Text(started, style: .timer).monospacedDigit()
                    .frame(minWidth: 44, alignment: .trailing)
            }
            // One button under the finger from the first touch to the release.
            Image(systemName: recording ? "arrow.up.circle.fill" : "mic.circle.fill")
                .font(.title)
                .foregroundStyle(.tint)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0).onChanged { _ in
                    guard pressed == nil else { return }
                    pressed = (.now, !recording)
                    if !recording { begin() }
                }.onEnded { drag in
                    guard let press = pressed else { return }
                    pressed = nil
                    // A tap keeps recording. Holding sends on release, away from the button cancels.
                    let held = Date.now.timeIntervalSince(press.at) > 0.4
                    if held && hypot(drag.translation.width, drag.translation.height) > 80 { cancel() }
                    else if recording && (held || !press.began) { finish() }
                })
                .accessibilityElement()
                .accessibilityLabel(recording ? "Send voice note" : "Record voice note")
                .accessibilityAddTraits(.isButton)
                .accessibilityAction { if recording { finish() } else { begin() } }
        }
        .task(id: recording) {
            levels = []
            while recording, !Task.isCancelled {
                recorder?.updateMeters()
                // Speech lies between about -50 and -10 dB.
                var level = recorder.map { CGFloat(($0.averagePower(forChannel: 0) + 50) / 40) } ?? 0
                #if DEBUG && targetEnvironment(simulator)
                if workspace.isSample { level = 0.2 + 0.7 * abs(sin(Double(levels.count) * 0.7) * cos(Double(levels.count) * 0.23)) }
                #endif
                levels = (levels + [min(1, max(0.06, level))]).suffix(60)
                try? await Task.sleep(for: .milliseconds(70))
            }
        }
        .labelStyle(.iconOnly)
        // The app has one microphone, and stopping one recording would end the other.
        .disabled(Recorder.shared.started != nil)
        .task(id: permission) {
            guard permission == .requesting else { return }
            let allowed = await AVAudioApplication.requestRecordPermission()
            guard !Task.isCancelled else { return }
            guard allowed else {
                permission = .idle
                workspace.error = "Allow microphone access in Settings to record a voice note."
                return
            }
            permission = .granted
        }
        .onChange(of: permission == .granted && scene == .active) { _, start in
            guard start else { return }
            permission = .idle
            let session = AVAudioSession.sharedInstance()
            do {
                try session.setCategory(.record)
                let url = FileManager.default.temporaryDirectory.appending(path: "\(UUID()).m4a")
                let mic = try AVAudioRecorder(url: url, settings: [
                    AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 24000,
                    AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 32000
                ])
                recorder = mic
                mic.isMeteringEnabled = true
                try session.setActive(true)
                guard mic.record() else { throw CocoaError(.fileWriteUnknown) }
                started = .now
                recording = true
            } catch {
                cancel()
                workspace.error = "We couldn't start the microphone. Try again."
            }
        }
        .onDisappear(perform: cancel)
        .onChange(of: scene) { _, phase in
            if phase == .background || (phase != .active && recorder != nil) { cancel() }
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)) { _ in
            if recorder != nil { cancel() }
        }
    }

    private func begin() {
        #if DEBUG && targetEnvironment(simulator)
        if workspace.isSample {
            started = .now
            recording = true
            return
        }
        #endif
        if permission == .idle { permission = .requesting }
    }

    private func cancel() {
        permission = .idle
        recording = false
        guard let mic = recorder else { return }
        if mic.isRecording { mic.stop() }
        mic.deleteRecording()
        recorder = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func finish() {
        #if DEBUG && targetEnvironment(simulator)
        if workspace.isSample {
            cancel()
            send(.init(audio: Data(), length: Date.now.timeIntervalSince(started)))
            return
        }
        #endif
        guard let recorder else { return }
        defer { cancel() }
        let length = recorder.currentTime
        recorder.stop()
        guard length >= 0.3, let data = try? Data(contentsOf: recorder.url) else {
            workspace.error = "We couldn't save that recording. Try again."
            return
        }
        send(.init(audio: data, length: length))
    }
}

/// How well the microphone hears him, newest on the right.
private struct Wave: View {
    let levels: [CGFloat]

    var body: some View {
        Canvas { context, size in
            for (index, level) in levels.reversed().enumerated() {
                let x = size.width - CGFloat(index) * 5 - 3
                guard x >= 0 else { break }
                let height = max(3, level * size.height)
                context.fill(Path(roundedRect: CGRect(x: x, y: (size.height - height) / 2, width: 3, height: height),
                                  cornerRadius: 1.5), with: .foreground)
            }
        }
        .foregroundStyle(.primary.opacity(0.8))
        .frame(maxWidth: .infinity)
        .frame(height: 26)
        .accessibilityHidden(true)
    }
}
