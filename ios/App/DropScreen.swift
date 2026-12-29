import SwiftUI

/// The big button, alone on the screen.
struct DropScreen: View {
    let drops: Drops
    private let recorder = Recorder.shared
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let recording = recorder.started != nil
        VStack(spacing: 0) {
            HStack {
                Spacer()
                Button("Close", systemImage: "chevron.down") { dismiss() }
                    .labelStyle(.iconOnly)
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Color.quiet)
                    .frame(width: 44, height: 44)
            }
            .opacity(recording ? 0 : 1)
            Spacer()
            VStack(spacing: 14) {
                if let started = recorder.started {
                    Text(started, style: .timer)
                        .font(.system(size: 64, weight: .light, design: .rounded)).monospacedDigit()
                        .foregroundStyle(Color.strong)
                        .multilineTextAlignment(.center)
                    Loudness(levels: recorder.levels).frame(height: 44).padding(.horizontal, 40)
                } else {
                    if drops.stage == .sent {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 56)).foregroundStyle(Color.strong)
                            .transition(.scale.combined(with: .opacity))
                            .accessibilityHidden(true)
                    }
                    Text(line)
                        .font(.title2.weight(.medium))
                        .foregroundStyle([.refused, .failed].contains(drops.stage) ? Color.attention : .strong)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 32)
                    if drops.stage == .sending { ProgressView() }
                }
            }
            .frame(height: 150)
            .animation(.snappy, value: drops.stage)
            Spacer()
            RecordButton(recording: recording, side: 212, loudness: recorder.levels.last ?? 0) {
                Task { recording ? await drops.finish() : try? await drops.begin() }
            }
            Spacer()
            Button(DropText.discard) { Task { await drops.cancel() } }
                .font(.body.weight(.medium))
                .foregroundStyle(Color.quiet)
                .frame(minWidth: 120, minHeight: 52)
                .opacity(recording ? 1 : 0)
                .disabled(!recording)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 12)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.canvas.ignoresSafeArea())
        .sensoryFeedback(.impact, trigger: recording)
        .sensoryFeedback(.success, trigger: drops.stage == .sent) { _, sent in sent }
        .task(id: drops.stage == .sent && !recording) {
            // For a moment he sees that it's sent. Then comes the list, where the task shows up.
            guard drops.stage == .sent, !recording, (try? await Task.sleep(for: .seconds(1.2))) != nil else { return }
            AppDelegate.workspace.full = false
            dismiss()
        }
    }

    private var line: String {
        switch drops.stage {
        case .idle: DropText.idle
        case .sending: ""
        case .sent: DropText.sent
        case .offline: DropText.offline
        case .locked: DropText.locked
        case .refused: DropText.refused
        case .failed: DropText.failed
        }
    }
}

/// Red to start. While it records, a halo follows his voice and the arrow says that a press sends.
struct RecordButton: View {
    let recording: Bool
    let side: CGFloat
    var loudness: CGFloat = 0
    let press: () -> Void

    var body: some View {
        Button(action: press) {
            ZStack {
                Circle().fill(Color.record.opacity(0.22))
                    .scaleEffect(recording ? 1.02 + 0.2 * loudness : 1)
                    .animation(.easeOut(duration: 0.12), value: loudness)
                Circle().fill(Color.record).padding(side * 0.07)
                Image(systemName: recording ? "arrow.up" : "mic.fill")
                    .font(.system(size: side * 0.32, weight: .semibold))
                    .foregroundStyle(.white)
                    .contentTransition(.symbolEffect(.replace))
            }
            .frame(width: side, height: side)
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(recording ? DropText.send : DropText.name)
    }
}

private struct Loudness: View {
    let levels: [CGFloat]

    var body: some View {
        Canvas { context, size in
            for (index, level) in levels.reversed().enumerated() {
                let x = size.width - CGFloat(index) * 6 - 4
                guard x >= 0 else { break }
                let height = max(3, level * size.height)
                context.fill(Path(roundedRect: CGRect(x: x, y: (size.height - height) / 2, width: 3, height: height),
                                  cornerRadius: 1.5), with: .color(.strong))
            }
        }
        .accessibilityHidden(true)
    }
}
