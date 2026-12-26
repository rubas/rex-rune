import SwiftUI

struct TerminalView: View {
    @Bindable var workspace: Workspace
    let item: Terminal
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.verticalSizeClass) private var height
    @FocusState private var replying: Bool
    @ScaledMetric(relativeTo: .body) private var lineHeight: CGFloat = 23
    @State private var replyTop: CGFloat = .infinity
    @State private var recording = false
    /// The unfolded phone shows the page of a question first, as the desktop does.
    @State private var terminal = false
    @AppStorage("terminalPoints") private var points = 13.0

    private var background: UInt32 { workspace.frame?.bg ?? 0x181a21 }

    var body: some View {
        GeometryReader { bounds in
            let outer = width == .compact && height == .regular && bounds.safeAreaInsets.trailing > 0
            // Keep the first toolbar slot clear even with larger text and a tall keyboard.
            let available = bounds.frame(in: .global).maxY - 292 - 28
            let lines = outer ? min(6, max(1, Int(available / lineHeight))) : 6
            screen(outer: outer, lines: lines, height: bounds.size.height)
                .modifier(FitsTerminal(workspace: workspace, size: bounds.size, typing: replying))
        }
    }

    private func screen(outer: Bool, lines: Int, height: CGFloat) -> some View {
        let question = workspace.question(of: item)
        return VStack(spacing: 0) {
            // The open tasks take the place of the title, so another one is a tap away.
            if width == .compact { Switcher(workspace: workspace) }
            if width == .regular, !terminal, let page = question?.page {
                FilePage(workspace: workspace, file: RemoteFile(item: item, path: page))
                    .clipShape(.rect(cornerRadius: 12))
                    .padding(8)
            } else if let frame = workspace.frame {
                Screen(workspace: workspace, item: item, snapshot: frame, points: $points)
                    .id(item.id)
                    .environment(\.openURL, OpenURLAction { workspace.open($0, from: item) })
                    .simultaneousGesture(DragGesture(minimumDistance: 30).onEnded { drag in
                        if drag.translation.height > 30 { replying = false }
                    }, isEnabled: replying)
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
            VStack(spacing: 0) {
                if let question, !recording {
                    if !replying { header(question, outer: outer) }
                    if !outer {
                        QuestionCard(workspace: workspace, item: item, question: question, typing: replying,
                                     limit: height * 0.55)
                    }
                }
                Composer(workspace: workspace, item: item, lines: lines, recording: $recording,
                         replying: $replying)
            }
            .background(Color.dock.ignoresSafeArea())
            // A light terminal theme changes only the terminal.
            .environment(\.colorScheme, .dark)
            .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { replyTop = $0 }
            .ignoresSafeArea(.container, edges: .trailing)
        }
        .background(Color(rgb: background).ignoresSafeArea())
        .preferredColorScheme(Self.scheme(for: background))
        .onChange(of: item.id) { terminal = false }
        .navigationTitle(width == .regular ? item.title : "")
        .navigationSubtitle(width == .regular ? "\(item.project) / \(item.host)" : "")
        .navigationBarTitleDisplayMode(.inline)
        .sheet(item: $workspace.file) { FileView(workspace: workspace, file: $0) }
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                // Duo's native toolbar can extend over a full-width reply. Leave room for
                // the glass around its last button as the keyboard and longer drafts move up.
                if outer {
                    if question == nil {
                        if replyTop >= 554 {
                            navigationKeys
                        } else if replyTop >= 344 {
                            terminalKey(.enter)
                        }
                    }
                    Menu("Terminal controls", systemImage: "ellipsis") {
                        if question != nil || replyTop < 554 {
                            navigationKeys
                            Divider()
                        }
                        ForEach([TerminalKey.escape, .tab, .interrupt], id: \.self) { terminalKey($0) }
                        Divider()
                        view
                        Divider()
                        TaskActions(workspace: workspace, item: item)
                    }
                } else {
                    Menu("Terminal keys", systemImage: "keyboard") {
                        ForEach(TerminalKey.allCases, id: \.self) { key in
                            terminalKey(key)
                        }
                    }
                    Menu("Task actions", systemImage: "ellipsis") {
                        view
                        Divider()
                        TaskActions(workspace: workspace, item: item)
                    }
                }
            }
        }
    }

    private func header(_ question: Question, outer: Bool) -> some View {
        let asking = workspace.asking
        return HStack(spacing: 8) {
            if outer {
                QuickAnswers(workspace: workspace, item: item, question: question).padding(.leading, -8)
            } else if asking.count > 1, let index = asking.firstIndex(where: { $0.id == item.id }) {
                Text("\(index + 1) of \(asking.count)")
                    .font(.footnote.weight(.semibold)).monospacedDigit().foregroundStyle(Color.quiet)
            }
            Spacer(minLength: 0)
            if let page = question.page {
                if width == .regular {
                    Button(terminal ? "Page" : "Terminal") { terminal.toggle() }
                } else {
                    Button("Page") { workspace.file = RemoteFile(item: item, path: page) }
                }
            }
        }
        .buttonStyle(SmallButton())
        .padding(.leading, 14)
        .padding(.trailing, 10)
        .frame(height: 46)
    }

    @ViewBuilder private var view: some View {
        paging
        Toggle("Fit to screen", systemImage: "arrow.left.and.right.text.vertical", isOn: $workspace.fits)
    }

    private var navigationKeys: some View {
        ForEach(TerminalKey.navigation, id: \.self) { key in
            terminalKey(key)
        }
    }

    private func terminalKey(_ key: TerminalKey) -> some View {
        Button(key.label, systemImage: key.symbol) { workspace.send(key, to: item) }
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
}

/// Gives the program the size of the open terminal, also while only its end shows in the dock.
struct FitsTerminal: ViewModifier {
    let workspace: Workspace
    let size: CGSize
    let typing: Bool
    @Environment(\.horizontalSizeClass) private var width
    @AppStorage("terminalPoints") private var points = 13.0

    private struct Fit: Equatable {
        let size: CGSize
        let points: Double
        let typing: Bool
    }

    func body(content: Content) -> some View {
        content.onChange(of: Fit(size: size, points: points, typing: typing), initial: true) { _, fit in
            // The keyboard covers rows. It never changes the size that the program sees.
            guard !fit.typing else { return }
            let cell = TerminalFont(points: fit.points).cell
            let margin = ScrollGeometry.terminalPadding * 2
            let bars: CGFloat = width == .compact ? 56 + Switcher.height : 56
            workspace.fit(Grid(cols: max(20, Int((fit.size.width - margin) / cell.width)),
                               rows: max(10, Int((fit.size.height - bars - margin) / cell.height))))
        }
    }
}

/// His reply to a task: text, photos or his voice.
struct Composer: View {
    let workspace: Workspace
    let item: Terminal
    let lines: Int
    @Binding var recording: Bool
    @FocusState.Binding var replying: Bool
    /// What the agent asked when he began to talk.
    @State private var asked: Question?

    var body: some View {
        let text = Binding(get: { workspace.drafts[item.id] ?? "" },
                           set: { workspace.drafts[item.id] = $0 })
        let attached = Binding(get: { workspace.attached[item.id] ?? Attachments() },
                               set: { workspace.attached[item.id] = $0.isEmpty ? nil : $0 })
        let empty = text.wrappedValue.isEmpty
        let ready = workspace.reaches(item)
        let speaks = recording || (item.voice && empty && attached.wrappedValue.voice == nil)
        return VStack(spacing: 0) {
            if !attached.wrappedValue.isEmpty, !recording { AttachmentStrip(attached: attached) }
            HStack(alignment: .bottom, spacing: 4) {
                if !recording {
                    if item.agent { AttachButton(attached: attached) }
                    // An agent reads prose. A shell must get exactly what was typed.
                    TextField("Reply", text: text, prompt: Text("Reply").foregroundStyle(Color.quiet),
                              axis: .vertical)
                        .lineLimit(1...lines)
                        .focused($replying)
                        .autocorrectionDisabled(!item.agent)
                        .textInputAutocapitalization(item.agent ? .sentences : .never)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                        .frame(minHeight: 44)
                        .background(Color.raised, in: .rect(cornerRadius: 14))
                        .id(item.id)
                    // A photo brings a second button on the right, which would move them.
                    if !replying, attached.wrappedValue.isEmpty { QuestionSteps(workspace: workspace, item: item) }
                }
                if speaks {
                    VoiceNote(workspace: workspace, ready: ready, recording: $recording) { voice in
                        attached.wrappedValue.voice = voice
                        if workspace.question(of: item) == asked { workspace.reply(to: item) }
                        else { workspace.error = Workspace.changed }
                    }
                    .id(item.id)
                }
                if !recording, !speaks || !attached.wrappedValue.isEmpty {
                    Button("Send", systemImage: "arrow.up.circle.fill") { workspace.reply(to: item) }
                        .labelStyle(.iconOnly).font(.title)
                        .frame(minWidth: 44, minHeight: 44)
                        .disabled(!ready || attached.wrappedValue.loading > 0 || (empty && attached.wrappedValue.isEmpty))
                }
            }
            .onChange(of: recording) { if recording { asked = workspace.question(of: item) } }
            .padding(.leading, item.agent && !recording ? 4 : 8)
            .padding(.trailing, 8)
            .padding(.vertical, 6)
            // He sees who takes his answer, or what the agent asks now, before he sends more.
            .onChange(of: workspace.question(of: item)) { replying = false }
        }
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

/// The terminal's face at the size he pinched to, and the cell it needs.
@MainActor struct TerminalFont {
    let regular, bold: UIFont
    let cell: CGSize

    init(points: Double) {
        let size = UIFontMetrics(forTextStyle: .footnote).scaledValue(for: points)
        regular = .monospacedSystemFont(ofSize: size, weight: .regular)
        bold = .monospacedSystemFont(ofSize: size, weight: .bold)
        cell = CGSize(width: ("0" as NSString).size(withAttributes: [.font: regular]).width,
                      height: regular.lineHeight)
    }

    private static var widths: [String: CGFloat] = [:]

    /// What a character from another font lacks to fill its cells, so that columns stay straight.
    func gap(after character: Character) -> CGFloat {
        guard !character.isASCII else { return 0 }
        let text = String(character), key = "\(regular.pointSize)" + text
        let width = Self.widths[key] ?? (text as NSString).size(withAttributes: [.font: regular]).width
        Self.widths[key] = width
        let cells: CGFloat = width > cell.width * 1.5 ? 2 : 1
        return cells * cell.width - width
    }
}

struct Screen: View {
    let workspace: Workspace
    let item: Terminal
    let snapshot: Snapshot
    @Binding var points: Double
    /// Only the end shows, so empty rows would hide what the agent said.
    var brief = false
    @State private var position = ScrollPosition()
    @State private var viewport: ScrollGeometry?
    @State private var scrolled = 0
    @State private var pinched: Double?

    var body: some View {
        let font = TerminalFont(points: points)
        SwiftUI.Group {
            if workspace.fitted { fitted(font) } else { panned(font) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .transaction { $0.animation = nil }
        .simultaneousGesture(MagnifyGesture().onChanged { pinch in
            let start = pinched ?? points
            pinched = start
            points = min(22, max(9, (start * pinch.magnification).rounded()))
        }.onEnded { _ in pinched = nil })
    }

    /// The program draws for this width, so only its history lies outside of the screen.
    private func fitted(_ font: TerminalFont) -> some View {
        let last = max(snapshot.rows.lastIndex { !isEmpty($0) } ?? 0,
                       snapshot.cursor?.last ?? 0)
        return GeometryReader { space in
            let rows = snapshot.rows.prefix(last + 1).reduce(into: [[Run]]()) { rows, row in
                if brief, isEmpty(row), rows.last.map(isEmpty) == true { return }
                rows.append(row)
            }
            let height = CGFloat(rows.count) * font.cell.height + ScrollGeometry.terminalPadding * 2
            Text(content(rows, font))
                .fixedSize()
                .textSelection(.enabled)
                .padding(ScrollGeometry.terminalPadding)
                .frame(width: space.size.width, height: space.size.height,
                       alignment: height > space.size.height ? .bottomLeading : .topLeading)
                .contentShape(Rectangle())
                .simultaneousGesture(DragGesture(minimumDistance: 12).onChanged { drag in
                    turn(to: drag.translation.height, font)
                }.onEnded { drag in
                    turn(to: drag.predictedEndTranslation.height, font)
                    scrolled = 0
                })
        }
    }

    private func isEmpty(_ row: [Run]) -> Bool {
        row.allSatisfy { $0.text.allSatisfy(\.isWhitespace) }
    }

    private func turn(to height: CGFloat, _ font: TerminalFont) {
        let lines = Int(height / font.cell.height)
        guard lines != scrolled else { return }
        workspace.scroll(item, lines: scrolled - lines)
        scrolled = lines
    }

    private func panned(_ font: TerminalFont) -> some View {
        ScrollView([.horizontal, .vertical]) {
            Text(content(snapshot.rows, font))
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
    }

    // Move only when the cursor or viewport changes. A manual pan stays put.
    private func revealCursor() {
        if let offset = viewport?.terminalOffset(for: snapshot) {
            position.scrollTo(point: offset)
        }
    }

    private func content(_ rows: [[Run]], _ font: TerminalFont) -> AttributedString {
        var result = AttributedString()
        for (index, line) in rows.enumerated() {
            if index > 0 { result += AttributedString("\n") }
            for run in line {
                var part = AttributedString()
                // One attribute run per stretch of plain text, and one per character that needs a gap.
                var plain = ""
                for character in run.text {
                    let gap = font.gap(after: character)
                    if abs(gap) < 0.01 { plain.append(character); continue }
                    part += AttributedString(plain)
                    plain = ""
                    var odd = AttributedString(String(character))
                    odd.kern = gap
                    part += odd
                }
                part += AttributedString(plain)
                part.font = Font(run.bold ? font.bold : font.regular)
                part.foregroundColor = Color(rgb: run.fg)
                if run.bg != snapshot.bg { part.backgroundColor = Color(rgb: run.bg) }
                if let link = run.link.flatMap({ $0.hasPrefix("/") ? URL(filePath: $0) : URL(string: $0) }) {
                    part.link = link
                    part.underlineStyle = .single
                }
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
