import SwiftUI

/// What an agent asks, with a tap for each answer.
struct QuestionCard: View {
    let workspace: Workspace
    let item: Terminal
    let question: Question
    let typing: Bool
    let limit: CGFloat
    @State private var needed: CGFloat = 0
    /// The choices matter more than a long reason.
    @State private var more = false

    var body: some View {
        ScrollView {
            content.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { needed = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
        .frame(height: min(limit, needed))
        .onChange(of: question) { more = false }
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 3) {
                Text(question.text)
                    .font(.headline)
                    .foregroundStyle(Color.strong)
                    .lineLimit(typing ? 2 : nil)
                if let why = question.why, !typing {
                    Text(why).font(.footnote).foregroundStyle(Color.quiet)
                        .lineLimit(more ? nil : 2)
                        .contentShape(Rectangle())
                        .onTapGesture { more.toggle() }
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            if !typing && !question.choices.isEmpty {
                ViewThatFits(in: .horizontal) {
                    choices(columns: 2)
                    choices(columns: 1)
                }
                .disabled(!workspace.reaches(item))
                .modifier(Settles(question: question))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 14)
        .padding(.bottom, 8)
    }

    private func choices(columns: Int) -> some View {
        let numbered = Array(question.choices.enumerated())
        return VStack(spacing: 8) {
            ForEach(Array(stride(from: 0, to: numbered.count, by: columns)), id: \.self) { start in
                HStack(spacing: 8) {
                    ForEach(numbered[start..<min(start + columns, numbered.count)], id: \.offset) { index, choice in
                        Button {
                            workspace.choose(index, of: question, for: item)
                        } label: {
                            HStack(spacing: 10) {
                                Number(index: index, side: 22)
                                Text(choice)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(Color.strong)
                                    .multilineTextAlignment(.leading)
                                    .fixedSize(horizontal: columns > 1, vertical: true)
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .background(Color.raised, in: .rect(cornerRadius: 12))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                    if start + columns > numbered.count { Color.clear.frame(maxWidth: .infinity, maxHeight: 1) }
                }
            }
        }
    }
}

/// The way to the other questions, beside the reply, where it never moves under his thumb.
struct QuestionSteps: View {
    let workspace: Workspace
    let item: Terminal

    var body: some View {
        if let previous = workspace.question(-1, from: item), let next = workspace.question(1, from: item) {
            HStack(spacing: 0) {
                step("Previous question", "chevron.left", to: previous)
                step("Next question", "chevron.right", to: next)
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

/// The choices over a terminal, which already shows their words.
struct QuickAnswers: View {
    let workspace: Workspace
    let item: Terminal
    let question: Question

    var body: some View {
        HStack(spacing: 2) {
            ForEach(Array(question.choices.enumerated()), id: \.offset) { index, choice in
                Button { workspace.choose(index, of: question, for: item) } label: {
                    Number(index: index, side: 32)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(choice)
            }
        }
        .disabled(!workspace.reaches(item))
        .modifier(Settles(question: question))
    }
}

private struct Number: View {
    let index: Int
    let side: CGFloat

    var body: some View {
        Text(index + 1, format: .number)
            .font((side > 30 ? Font.callout : .footnote).weight(.bold)).monospacedDigit()
            .foregroundStyle(Color.dock)
            .frame(width: side, height: side)
            .background(Color.attention, in: .rect(cornerRadius: side * 0.28))
    }
}

/// A fast second tap must not answer the question that slid under the finger.
private struct Settles: ViewModifier {
    let question: Question
    @State private var settled = false

    func body(content: Content) -> some View {
        content
            .allowsHitTesting(settled)
            .task(id: question) {
                settled = false
                try? await Task.sleep(for: .milliseconds(350))
                settled = !Task.isCancelled
            }
    }
}
