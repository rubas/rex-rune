import SwiftUI

/// The folded phone: the list above, and what he deals with now under his thumb.
struct Home: View {
    @Bindable var workspace: Workspace

    @State private var typing = false

    var body: some View {
        GeometryReader { bounds in
            content.modifier(FitsTerminal(workspace: workspace, size: bounds.size, typing: typing))
        }
    }

    private var content: some View {
        VStack(spacing: 0) {
            Sidebar(workspace: workspace, split: false)
            if let item = workspace.selected {
                Dock(workspace: workspace, item: item, typing: $typing)
                    .ignoresSafeArea(.container, edges: .trailing)
                    .transition(.move(edge: .bottom))
            }
        }
        .background(Color.canvas.ignoresSafeArea())
        .animation(.snappy(duration: 0.2), value: workspace.selected == nil)
        .navigationDestination(isPresented: $workspace.full) {
            if let item = workspace.selected {
                TerminalView(workspace: workspace, item: item)
            }
        }
        // Above the keyboard, the glass of these buttons would cover the dock.
        .toolbarVisibility(typing ? .hidden : .automatic, for: .navigationBar)
        .sheet(item: $workspace.file) { FileView(workspace: workspace, file: $0) }
        .onChange(of: workspace.asking.first?.id, initial: true) { _, first in
            if workspace.selection == nil { workspace.selection = first }
        }
    }
}

private struct Dock: View {
    let workspace: Workspace
    let item: Terminal
    @Binding var typing: Bool
    @FocusState private var replying: Bool
    @State private var recording = false
    @AppStorage("terminalPoints") private var points = 13.0

    var body: some View {
        let question = workspace.question(of: item)
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                HStack(spacing: 8) {
                    ProjectBadge(project: item.project, side: 22)
                    Text(item.title).font(.subheadline.weight(.semibold)).foregroundStyle(Color.strong).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let page = question?.page {
                    Button("Page") { workspace.file = RemoteFile(item: item, path: page) }
                }
                Button("Terminal") { workspace.full = true }
            }
            .buttonStyle(SmallButton())
            .padding(.leading, 14)
            .padding(.trailing, 10)
            .frame(height: 48)
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
            if let question {
                if !recording || !question.choices.isEmpty {
                    QuestionCard(workspace: workspace, item: item, question: question,
                                 typing: replying || recording, limit: 266)
                }
            } else if !replying {
                if let frame = workspace.frame {
                    Screen(workspace: workspace, item: item, snapshot: frame, points: $points, brief: true)
                        .frame(height: 224)
                        .mask {
                            LinearGradient(stops: [.init(color: .clear, location: 0),
                                                   .init(color: .black, location: 0.14)],
                                           startPoint: .top, endPoint: .bottom)
                        }
                        .background(Color(rgb: frame.bg))
                        .environment(\.openURL, OpenURLAction { workspace.open($0, from: item) })
                        .onTapGesture { workspace.full = true }
                } else if workspace.held == item.id {
                    // The list above must not move twice while his answer goes out.
                    Color.clear.frame(height: 224)
                }
            }
            Composer(workspace: workspace, item: item, lines: 5, recording: $recording,
                     replying: $replying)
        }
        .onChange(of: replying) { typing = replying }
        .background(alignment: .top) {
            UnevenRoundedRectangle(topLeadingRadius: 16, topTrailingRadius: 16)
                .fill(Color.dock)
                .ignoresSafeArea(edges: .bottom)
        }
    }
}

/// The tasks that need him, his pins and what is ready, over an open terminal.
struct Switcher: View {
    static let height: CGFloat = 48
    let workspace: Workspace

    var body: some View {
        HStack(spacing: 0) {
            // While he reads something else, what waits stays one tap away.
            if let first = workspace.asking.first, workspace.selection != workspace.held,
               workspace.selected.flatMap(workspace.question) == nil {
                Button { workspace.selection = first.id } label: {
                    Text(workspace.asking.count, format: .number)
                        .font(.footnote.weight(.bold)).monospacedDigit()
                        .foregroundStyle(Color.canvas)
                        .frame(minWidth: 34, minHeight: 34)
                        .background(Color.attention, in: .rect(cornerRadius: 10))
                        .frame(height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.leading, 8)
                .accessibilityLabel("Needs you")
            }
            tabs
            // Beside the safe area, the strip would scroll on beneath the clock.
            Color.clear.frame(width: 1)
        }
        .frame(height: Self.height)
    }

    private var tabs: some View {
        ScrollViewReader { scroll in
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    ForEach(workspace.switcher) { item in
                        let current = item.id == workspace.selection
                        Button { workspace.selection = item.id } label: {
                            HStack(spacing: 6) {
                                ProjectBadge(project: item.project, side: 20)
                                Text(item.title)
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(current ? Color.strong : .quiet)
                                    .lineLimit(1)
                                    .frame(maxWidth: current ? 190 : 96)
                                    .fixedSize(horizontal: true, vertical: false)
                                if workspace.question(of: item) != nil {
                                    Circle().fill(Color.attention).frame(width: 7, height: 7)
                                        .accessibilityLabel("Needs you")
                                }
                            }
                            .padding(.horizontal, 8)
                            .frame(height: 34)
                            .background(current ? Color.raised : Color.dock.opacity(0.7), in: .rect(cornerRadius: 10))
                            .frame(height: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .id(item.id)
                        .accessibilityAddTraits(current ? .isSelected : [])
                    }
                }
                .padding(.leading, 8)
                .padding(.trailing, 20)
            }
            .scrollIndicators(.hidden)
            .frame(height: Self.height)
            .clipped()
            .mask {
                HStack(spacing: 0) {
                    LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: 8)
                    Color.black
                    LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: 20)
                }
            }
            .onChange(of: workspace.selection, initial: true) { _, id in
                withAnimation { scroll.scrollTo(id, anchor: .center) }
            }
        }
    }
}
