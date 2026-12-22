import SwiftUI

struct TerminalView: View {
    @Bindable var workspace: Workspace
    let item: Terminal
    let showingTasks: Bool
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.verticalSizeClass) private var height
    @FocusState private var replying: Bool
    @ScaledMetric(relativeTo: .body) private var lineHeight: CGFloat = 23
    @State private var replyTop: CGFloat = .infinity
    @State private var recordingAgent: UInt64?
    private var recording: Bool { recordingAgent != nil }

    private var background: UInt32 { workspace.frame?.bg ?? 0x181a21 }

    var body: some View {
        GeometryReader { bounds in
            let outer = width == .compact && height == .regular && bounds.safeAreaInsets.trailing > 0
            // Keep the first toolbar slot clear even with larger text and a tall keyboard.
            let available = bounds.frame(in: .global).maxY - 292 - 28
            let lines = outer ? min(6, max(1, Int(available / lineHeight))) : 6
            terminal(outer: outer, lines: lines)
        }
    }

    private func terminal(outer: Bool, lines: Int) -> some View {
        VStack(spacing: 0) {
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
            composer(lines: lines)
                .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { replyTop = $0 }
                .ignoresSafeArea(.container, edges: outer ? .trailing : [])
        }
        .background(Color(rgb: background).ignoresSafeArea())
        .preferredColorScheme(Self.scheme(for: background))
        .onChange(of: showingTasks) { _, visible in
            if visible { replying = false }
        }
        .navigationTitle(item.title)
        .navigationSubtitle("\(item.project) / \(item.host)")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                // Duo's native toolbar can extend over a full-width reply. Leave room for
                // the glass around its last button as the keyboard and longer drafts move up.
                if outer {
                    if replyTop >= 554 {
                        navigationKeys
                    } else if replyTop >= 344 {
                        terminalKey(.enter)
                    }
                    Menu("Terminal controls", systemImage: "ellipsis") {
                        if replyTop < 554 {
                            navigationKeys
                            Divider()
                        }
                        paging
                        Divider()
                        TaskActions(workspace: workspace, item: item)
                    }
                } else {
                    Menu("Terminal keys", systemImage: "keyboard") {
                        ForEach(TerminalKey.allCases, id: \.self) { key in
                            terminalKey(key)
                        }
                    }
                    paging
                    Menu("Task actions", systemImage: "ellipsis") {
                        TaskActions(workspace: workspace, item: item)
                    }
                }
            }
        }
    }

    private var navigationKeys: some View {
        ForEach(TerminalKey.navigation, id: \.self) { key in
            terminalKey(key)
        }
    }

    private func terminalKey(_ key: TerminalKey) -> some View {
        Button(key.label, systemImage: key.symbol) { workspace.send(item, key: key) }
            .disabled(workspace.frame == nil || busy || recording)
    }

    @ViewBuilder private var paging: some View {
        Button("Page up", systemImage: "arrow.up.to.line") { workspace.scroll(item, older: true) }
            .disabled(workspace.frame == nil)
        Button("Page down", systemImage: "arrow.down.to.line") { workspace.scroll(item, older: false) }
            .disabled(workspace.frame == nil)
    }

    // The host owns the grid colours. Match system chrome to the background by
    // choosing the higher of the black and white contrast ratios.
    static func scheme(for rgb: UInt32) -> ColorScheme {
        func linear(_ shift: Int) -> Double {
            let channel = Double(rgb >> shift & 255) / 255
            return channel <= 0.04045 ? channel / 12.92 : pow((channel + 0.055) / 1.055, 2.4)
        }
        let luminance = 0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        return luminance + 0.05 > sqrt(1.05 * 0.05) ? .light : .dark
    }

    private var busy: Bool {
        item.server.map { workspace.pending[$0] != nil } ?? false
    }

    private func composer(lines: Int) -> some View {
        let text = Binding(get: { workspace.drafts[item.id] ?? "" },
                           set: { workspace.drafts[item.id] = $0 })
        return HStack(alignment: .bottom, spacing: 8) {
            if !recording {
                TextField("Reply", text: text, prompt: Text("Reply").foregroundStyle(Color.primary.opacity(0.7)),
                          axis: .vertical)
                    .lineLimit(1...lines)
                    .focused($replying)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)
                    .background(.primary.opacity(0.1), in: .rect(cornerRadius: 22))
                    .id(item.id)
            }
            if recording || (workspace.frame?.voice != nil && text.wrappedValue.isEmpty && !busy) {
                VoiceNote(workspace: workspace, item: item, recordingAgent: $recordingAgent)
                    .id(item.id)
            } else {
                Button("Send", systemImage: "arrow.up.circle.fill") { workspace.send(item) }
                    .labelStyle(.iconOnly).font(.title)
                    .frame(minWidth: 44, minHeight: 44)
                    .disabled(workspace.isSample || workspace.frame == nil || text.wrappedValue.isEmpty || busy)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
    }
}

nonisolated enum TerminalKey: String, CaseIterable, Encodable {
    case left = "arrow_left", up = "arrow_up", down = "arrow_down", right = "arrow_right", enter

    case escape, tab, backspace, interrupt = "ctrl+c"

    static let navigation: [Self] = [.left, .up, .down, .right, .enter]

    var label: String {
        switch self {
        case .left: "Left"
        case .up: "Up"
        case .down: "Down"
        case .right: "Right"
        case .interrupt: "Ctrl+C"
        default: rawValue.capitalized
        }
    }

    var symbol: String {
        switch self {
        case .enter: "return"
        case .escape: "escape"
        case .tab: "arrow.right.to.line"
        case .backspace: "delete.left"
        case .interrupt: "stop"
        default: "arrow." + label.lowercased()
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
    @Environment(\.horizontalSizeClass) private var width
    let snapshot: Snapshot
    @State private var position = ScrollPosition()
    @State private var viewport: ScrollGeometry?

    var body: some View {
        ScrollView([.horizontal, .vertical]) {
            Text(content)
                .fixedSize()
                .textSelection(.enabled)
                .padding(ScrollGeometry.terminalPadding)
        }
        .scrollPosition($position)
        .onScrollGeometryChange(for: ScrollGeometry.self) { $0 } action: { old, next in
            let first = viewport == nil
            viewport = next
            guard first || old.containerSize != next.containerSize || old.contentSize != next.contentSize else { return }
            // Keep a manual pan away from the cursor when the keyboard changes height.
            if !first && position.isPositionedByUser && old.terminalOffset(for: snapshot) != nil { return }
            revealCursor()
        }
        .onChange(of: snapshot.cursor) { revealCursor() }
        .scrollDismissesKeyboard(.interactively)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .clipped()
        .transaction { $0.animation = nil }
    }

    // Move only when the cursor or viewport changes. A manual pan stays put.
    private func revealCursor() {
        if let offset = viewport?.terminalOffset(for: snapshot) {
            position.scrollTo(point: offset)
        }
    }

    private var content: AttributedString {
        let font = Font.system(width == .compact ? .callout : .body, design: .monospaced)
        var result = AttributedString()
        for (index, line) in snapshot.rows.enumerated() {
            if index > 0 { result += AttributedString("\n") }
            for run in line {
                var part = AttributedString(run.text)
                part.font = font.weight(run.bold ? .bold : .regular)
                part.foregroundColor = Color(rgb: run.fg)
                if run.bg != snapshot.bg { part.backgroundColor = Color(rgb: run.bg) }
                result += part
            }
        }
        return result
    }
}

extension ScrollGeometry {
    static let terminalPadding: CGFloat = 8

    func terminalOffset(for snapshot: Snapshot) -> CGPoint? {
        guard let cursor = snapshot.cursor, cursor.count == 2,
              let cols = snapshot.cols, cols > 0, !snapshot.rows.isEmpty else { return nil }
        // visibleRect also spans the navigation bar and Duo's trailing toolbar.
        // The grid must fit inside the unobscured container, even while typing.
        let start = CGPoint(x: contentOffset.x + contentInsets.leading,
                            y: contentOffset.y + contentInsets.top)
        func offset(cell: Int, count: Int, length: CGFloat, start: CGFloat, visible: CGFloat) -> CGFloat {
            let padding = Self.terminalPadding * 2
            let width = (length - padding) / CGFloat(count)
            let left = CGFloat(cell) * width
            return max(0, min(left, max(start, left + width + padding - visible)))
        }
        let x = offset(cell: cursor[0], count: cols, length: contentSize.width,
                       start: start.x, visible: containerSize.width)
        let y = offset(cell: cursor[1], count: snapshot.rows.count, length: contentSize.height,
                       start: start.y, visible: containerSize.height)
        guard abs(x - start.x) > 0.5 || abs(y - start.y) > 0.5 else { return nil }
        return CGPoint(x: x, y: y)
    }
}
