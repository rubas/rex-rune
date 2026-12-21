import AVFAudio
import SwiftUI

struct VoiceNote: View {
    let workspace: Workspace
    let item: Terminal
    let target: Target
    let agent: UInt64
    @Binding var recording: Bool
    @Environment(\.scenePhase) private var scene
    @State private var recorder: AVAudioRecorder?
    @State private var started = Date.now
    private enum Permission { case idle, requesting, granted }
    @State private var permission = Permission.idle

    var body: some View {
        HStack(spacing: 8) {
            if recorder != nil {
                Button("Cancel recording", systemImage: "xmark") { cancel() }
                    .frame(minWidth: 44, minHeight: 44)
                Image(systemName: "waveform").foregroundStyle(.red)
                Text(started, style: .timer).monospacedDigit()
                Spacer()
                Button("Send voice note", systemImage: "arrow.up.circle.fill") { send() }
                    .font(.title)
                    .frame(minWidth: 44, minHeight: 44)
            } else {
                Button("Record voice note", systemImage: "mic.circle.fill") {
                    permission = .requesting
                }
                .font(.title)
                .frame(minWidth: 44, minHeight: 44)
                .disabled(permission != .idle)
            }
        }
        .labelStyle(.iconOnly)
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
                try session.setActive(true)
                guard mic.record() else { throw CocoaError(.fileWriteUnknown) }
                started = .now
                recording = true
            } catch {
                cancel()
                workspace.error = "We couldn't start the microphone. Try again."
            }
        }
        .onChange(of: target) { cancel() }
        .onChange(of: agent) { cancel() }
        .onDisappear { if recorder != nil { cancel() } }
        .onChange(of: scene) { _, phase in
            if phase == .background || (phase != .active && recorder != nil) { cancel() }
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)) { _ in
            if recorder != nil { cancel() }
        }
    }

    private func cancel() {
        permission = .idle
        guard let mic = recorder else { return }
        if mic.isRecording { mic.stop() }
        mic.deleteRecording()
        recording = false
        recorder = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func send() {
        guard let recorder else { return }
        defer { cancel() }
        let duration = recorder.currentTime
        recorder.stop()
        guard duration >= 0.1, let data = try? Data(contentsOf: recorder.url) else {
            workspace.error = "We couldn't save that recording. Try again."
            return
        }
        workspace.sendVoice(data, to: item, target: target, agent: agent)
    }
}
