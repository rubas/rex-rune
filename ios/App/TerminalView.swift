import SwiftUI

struct TerminalView: View {
    @Bindable var workspace: Workspace
    let item: Terminal

    var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 8) {
                Text(item.title).font(.title2.bold())
                if !item.topic.isEmpty {
                    Text(item.topic).lineLimit(3)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            if let frame = workspace.frame {
                Screen(snapshot: frame)
                    .id(item.id)
            } else if workspace.isSample {
                Spacer()
            } else if let server = item.server, workspace.status[server] == .offline {
                ContentUnavailableView {
                    Label("Server offline", systemImage: "wifi.slash")
                } actions: {
                    Button("Reconnect") { workspace.connect() }
                }
            } else {
                ProgressView("Opening terminal")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            composer
        }
        .navigationTitle(item.project == item.title ? "Terminal" : item.project)
        .navigationSubtitle(item.host)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            Menu("Task actions", systemImage: "ellipsis") {
                Section {
                    Button("Page up", systemImage: "arrow.up.to.line") { workspace.scroll(item, older: true) }
                    Button("Page down", systemImage: "arrow.down.to.line") { workspace.scroll(item, older: false) }
                }
                .disabled(workspace.frame == nil)
                TaskActions(workspace: workspace, item: item)
            }
        }
    }

    private var composer: some View {
        let busy = item.server.map { workspace.pending[$0] != nil } ?? false
        let text = Binding(get: { workspace.drafts[item.id] ?? "" },
                           set: { workspace.drafts[item.id] = $0 })
        return HStack(alignment: .bottom, spacing: 8) {
            Menu("Terminal keys", systemImage: "keyboard") {
                ForEach(TerminalKey.allCases, id: \.self) { key in
                    Button(key.label) { workspace.send(item, key: key) }
                }
            }
            .labelStyle(.iconOnly)
            .frame(minWidth: 44, minHeight: 44)
            .disabled(workspace.isSample || workspace.frame == nil || busy)
            TextField("Reply", text: text, axis: .vertical)
                .lineLimit(1...6)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(Color(uiColor: .secondarySystemBackground), in: .rect(cornerRadius: 20))
                .id(item.id)
            Button("Send", systemImage: "arrow.up.circle.fill") { workspace.send(item) }
                .labelStyle(.iconOnly).font(.title)
                .frame(minWidth: 44, minHeight: 44)
                .disabled(workspace.isSample || workspace.frame == nil || text.wrappedValue.isEmpty || busy)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 8)
    }
}

nonisolated enum TerminalKey: String, CaseIterable, Encodable {
    case enter, escape, tab, backspace
    case up = "arrow_up", down = "arrow_down", left = "arrow_left", right = "arrow_right"
    case interrupt = "ctrl+c"

    var label: String {
        switch self {
        case .up: "↑ Up"
        case .down: "↓ Down"
        case .left: "← Left"
        case .right: "→ Right"
        case .interrupt: "Ctrl+C"
        default: rawValue.capitalized
        }
    }
}

extension Color {
    init(rgb: UInt32) {
        self.init(.sRGB, red: Double(rgb >> 16 & 255) / 255,
                  green: Double(rgb >> 8 & 255) / 255, blue: Double(rgb & 255) / 255)
    }
}

private struct Screen: View {
    let snapshot: Snapshot

    var body: some View {
        ScrollView([.horizontal, .vertical]) {
            Text(content)
                .fixedSize()
                .textSelection(.enabled)
                .padding(8)
        }
        .scrollDismissesKeyboard(.interactively)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .clipped()
        .background(Color(rgb: snapshot.bg), ignoresSafeAreaEdges: [])
        .clipShape(.rect(cornerRadius: 16))
        .padding(.horizontal, 12)
        .transaction { $0.animation = nil }
    }

    private var content: AttributedString {
        var result = AttributedString()
        for (index, line) in snapshot.rows.enumerated() {
            if index > 0 { result += AttributedString("\n") }
            for run in line {
                var part = AttributedString(run.text)
                part.font = Font.system(.body, design: .monospaced).weight(run.bold ? .bold : .regular)
                part.foregroundColor = Color(rgb: run.fg)
                if run.bg != snapshot.bg { part.backgroundColor = Color(rgb: run.bg) }
                result += part
            }
        }
        return result
    }
}
