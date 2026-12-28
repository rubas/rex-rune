import SwiftUI

/// The way to the other questions, beside the reply, where it never moves under his thumb.
struct QuestionSteps: View {
    let workspace: Workspace
    let item: Terminal

    var body: some View {
        if let near = workspace.questions(around: item) {
            HStack(spacing: 0) {
                step("Previous question", "chevron.left", to: near.previous)
                step("Next question", "chevron.right", to: near.next)
            }
            .background(Color.raised, in: .rect(cornerRadius: 14))
        }
    }

    private func step(_ label: String, _ symbol: String, to other: Terminal) -> some View {
        Button { workspace.selection = other.id } label: {
            Image(systemName: symbol)
                .font(.footnote.weight(.bold))
                .foregroundStyle(Color.action)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// The choices in one line under the terminal, with enough of their words to tell them apart.
struct Answers: View {
    let workspace: Workspace
    let item: Terminal
    let question: Question

    var body: some View {
        HStack(spacing: 6) {
            ForEach(Array(question.choices.enumerated()), id: \.offset) { index, choice in
                Button { workspace.choose(index, of: question, for: item) } label: {
                    HStack(spacing: 6) {
                        Text(index + 1, format: .number)
                            .font(.footnote.weight(.bold)).monospacedDigit()
                            .foregroundStyle(Color.dock)
                            .frame(width: 22, height: 22)
                            .background(Color.attention, in: .rect(cornerRadius: 7))
                        Text(choice)
                            .font(.footnote.weight(.medium))
                            .foregroundStyle(Color.strong)
                            .lineLimit(3)
                            .multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 7)
                    .padding(.vertical, 4)
                    .frame(maxWidth: .infinity, minHeight: 46, maxHeight: .infinity)
                    .background(Color.raised, in: .rect(cornerRadius: 12))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(choice)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
        .padding(.horizontal, 8)
        .padding(.top, 8)
        .disabled(!workspace.reaches(item))
    }
}
