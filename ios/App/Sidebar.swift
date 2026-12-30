import SwiftUI

struct Sidebar: View {
    @Bindable var workspace: Workspace
    let split: Bool
    @State private var searching = false
    @FocusState private var focusSearch: Bool
    private static let quiet: [Group] = [.running, .watching, .idle, .snoozed]

    var body: some View {
        ScrollViewReader { scroll in
            list.safeAreaInset(edge: .bottom, spacing: 0) {
                if let closed = workspace.closed { ClosedBar(workspace: workspace, item: closed) }
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if workspace.query.isEmpty {
                    VStack(spacing: 0) {
                        // The rows fade out above the button, never behind it.
                        LinearGradient(colors: [.canvas.opacity(0), .canvas], startPoint: .top, endPoint: .bottom)
                            .frame(height: 14)
                        RecordButton(recording: false, side: 84) {
                            Drops.shared.presented = true
                            Task { try? await Drops.shared.begin() }
                        }
                        .frame(maxWidth: .infinity)
                        .background(Color.canvas)
                        counts(scroll)
                    }
                }
            }
            .onChange(of: workspace.selection) { _, id in
                if let id { withAnimation { scroll.scrollTo(id) } }
            }
            .onChange(of: workspace.starting) { _, note in
                // Only from the big button, or the list would move under his thumb.
                guard note != nil, Drops.shared.presented else { return }
                Task {
                    // The list knows the row only once it has drawn it.
                    try? await Task.sleep(for: .milliseconds(50))
                    scroll.scrollTo(Group.voice, anchor: .top)
                }
            }
        }
    }

    private var list: some View {
        List {
            if workspace.query.isEmpty {
                ForEach(Group.allCases.filter { !Self.quiet.contains($0) }, id: \.self) { section($0) }
                ForEach(Self.quiet.filter { !workspace.folded.contains($0) }, id: \.self) { section($0) }
            } else {
                ForEach(workspace.found) { TaskRow(workspace: workspace, item: $0) }
            }
        }
        .listStyle(.plain)
        .listSectionSpacing(0)
        .environment(\.defaultMinListRowHeight, 10)
        .scrollContentBackground(.hidden)
        .background(Color.canvas)
        .contentMargins(.top, 0, for: .scrollContent)
        .toolbar {
            Button("Find a task", systemImage: "magnifyingglass") {
                searching = true
                focusSearch = true
            }
            .keyboardShortcut("f")
        }
        .safeAreaInset(edge: .top) {
            if searching {
                HStack {
                    TextField("Find a task or project", text: $workspace.query)
                        .autocorrectionDisabled()
                        .focused($focusSearch)
                        .padding(.horizontal, 12)
                        .frame(height: 40)
                        .background(Color.raised, in: .rect(cornerRadius: 10))
                    Button("Close search", systemImage: "xmark.circle.fill") {
                        searching = false
                        workspace.query = ""
                    }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                }
                .padding(.leading, 14)
                .background(Color.canvas)
            }
        }
        .overlay {
            if !workspace.query.isEmpty && workspace.found.isEmpty {
                ContentUnavailableView.search(text: workspace.query)
            }
        }
    }

    @ViewBuilder private func section(_ group: Group) -> some View {
        let families = workspace.families(in: group)
        let starting = group == .voice && workspace.starting != nil
        if starting || !families.isEmpty {
            let folded = workspace.folded.contains(group)
            // What he just answered stays in its place, but no longer counts.
            let count = starting ? 1 : group != .waiting ? families.count
                : families.count { $0.all.contains(where: workspace.waits) }
            header(group, folded: folded, count: count)
            if starting, !folded {
                HStack(spacing: 10) {
                    ProgressView().frame(width: 26)
                    Text(DropText.starting).font(.callout).foregroundStyle(Color.quiet)
                }
                .padding(.horizontal, 8)
                .frame(minHeight: 46)
                .accessibilityElement(children: .combine)
                .modifier(PlainRow())
            }
            if !folded {
                ForEach(families) { family in
                    let open = workspace.expanded.contains(family.id)
                    TaskRow(workspace: workspace, item: family.root, hasChildren: !family.children.isEmpty,
                            stopped: group == .pinned && workspace.stopped(family))
                    ForEach(family.children.filter { open || workspace.asks($0) }) { child in
                        TaskRow(workspace: workspace, item: child, nested: true)
                    }
                }
            }
        }
    }

    private func header(_ group: Group, folded: Bool, count: Int) -> some View {
        Button {
            withAnimation { workspace.folded.toggle(group) }
        } label: {
            HStack(spacing: 8) {
                Text(group.rawValue)
                Text(count, format: .number).monospacedDigit().opacity(0.7)
                Rectangle().fill(Color.hairline).frame(height: 1)
                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.bold))
                    .rotationEffect(.degrees(folded ? -90 : 0))
            }
            .font(.footnote.weight(.semibold))
            .foregroundStyle(group == .waiting ? Color.attention : .quiet)
            .padding(.horizontal, 8)
            .frame(minHeight: 34)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .modifier(PlainRow())
        .id(group)
        .accessibilityHint(folded ? "Shows the tasks" : "Hides the tasks")
    }

    /// What needs nothing from him takes one line for all of it, always at the same place.
    private func counts(_ scroll: ScrollViewProxy) -> some View {
        HStack(spacing: 6) {
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    ForEach(Self.quiet, id: \.self) { group in
                        let families = workspace.families(in: group)
                        let open = !workspace.folded.contains(group)
                        if !families.isEmpty {
                            Button {
                                workspace.folded.toggle(group)
                                guard !open, let first = families.first else { return }
                                Task {
                                    // The list knows the rows only once it has drawn them.
                                    try? await Task.sleep(for: .milliseconds(50))
                                    withAnimation { scroll.scrollTo(first.id, anchor: .center) }
                                }
                            } label: {
                                HStack(spacing: 5) {
                                    Text(group.rawValue)
                                    Text(families.count, format: .number).monospacedDigit().foregroundStyle(Color.strong)
                                }
                                .font(.footnote.weight(.semibold))
                                .foregroundStyle(open ? Color.strong : .quiet)
                                .lineLimit(1)
                                .fixedSize()
                                .padding(.horizontal, 9)
                                .frame(height: 30)
                                .background(open ? Color.raised : Color.dock, in: .capsule)
                                .frame(minHeight: 42)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityHint(open ? "Hides the tasks" : "Shows the tasks")
                        }
                    }
                }
            }
            .scrollIndicators(.hidden)
            .scrollBounceBehavior(.basedOnSize)
            let offline = workspace.status.values.filter(\.isDown).count
            let away = workspace.status.values.filter { $0 == .reconnecting }.count
            let word = offline > 0 ? "\(offline) offline" : away > 0 ? "\(away) reconnecting" : nil
            // Beside the terminal, the button for the servers has its own place.
            if (!split || word != nil) && !workspace.terminals.isEmpty {
                Button { workspace.showsServers = true } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "server.rack")
                        if let word { Text(word) }
                    }
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(offline > 0 ? Color.attention : .quiet)
                    .padding(.horizontal, 9)
                    .frame(height: 30)
                    .background(Color.dock, in: .capsule)
                    .frame(minWidth: 44, minHeight: 42)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(word.map { "Servers, \($0)" } ?? "Servers")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 10)
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
        .background(Color.canvas)
    }
}

private struct PlainRow: ViewModifier {
    func body(content: Content) -> some View {
        content
            .listRowInsets(EdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
    }
}

private struct TaskRow: View {
    let workspace: Workspace
    let item: Terminal
    var hasChildren = false
    var nested = false
    /// Pinned, and nothing in it goes on.
    var stopped = false

    var body: some View {
        let question = workspace.question(of: item)
        let selected = workspace.selection == item.id
        let answered = workspace.isAnswered(item)
        HStack(spacing: 10) {
            if nested {
                Color.clear.frame(width: 26, height: 1)
            } else {
                ProjectBadge(project: item.project)
            }
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(item.title)
                        .font(nested ? .subheadline.weight(.medium) : .callout.weight(.semibold))
                        .foregroundStyle(Color.strong)
                        .lineLimit(1)
                    let asks = nested && workspace.waits(item)
                    if asks || stopped {
                        Circle().fill(Color.attention).frame(width: 7, height: 7)
                            .accessibilityLabel(asks ? "Needs you" : "Not running")
                    }
                    Spacer(minLength: 4)
                    if let since = item.since {
                        TimelineView(.everyMinute) { now in
                            Text(Self.age(since, now.date))
                                .font(.caption).monospacedDigit()
                                .foregroundStyle(Color.quiet)
                        }
                    }
                }
                if !nested || question != nil || answered {
                    HStack(spacing: 6) {
                        if !nested {
                            Text(item.project).foregroundStyle(Color.strong.opacity(0.75)).layoutPriority(1)
                        }
                        let line = answered ? "Answered" : question?.text ?? item.topic
                        if line != item.project { Text(line).foregroundStyle(Color.quiet) }
                    }
                    .font(.footnote)
                    .lineLimit(1)
                }
            }
            if hasChildren {
                Button {
                    withAnimation { workspace.expanded.toggle(item.id) }
                } label: {
                    Image(systemName: "chevron.down")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(Color.quiet)
                        .rotationEffect(.degrees(workspace.expanded.contains(item.id) ? 0 : -90))
                        .frame(width: 32, height: 40)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("Subtasks")
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, nested ? 4 : 5)
        .frame(minHeight: nested ? 40 : 46)
        .background(selected ? Color.raised : .clear, in: .rect(cornerRadius: 10))
        .contentShape(Rectangle())
        .onTapGesture {
            workspace.open(item)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .modifier(PlainRow())
        .contextMenu { TaskActions(workspace: workspace, item: item) }
        .swipeActions(edge: .trailing) {
            if workspace.closes(item) {
                Button("Close", systemImage: "xmark") { withAnimation { workspace.close(item) } }
                    .tint(.red)
            }
            if workspace.snoozes[item.id] == nil {
                Button("Snooze", systemImage: "clock") { workspace.snooze(item) }
                    .tint(.indigo)
            }
        }
        .swipeActions(edge: .leading) {
            let pinned = workspace.pins.contains(item.id)
            Button(pinned ? "Unpin" : "Pin", systemImage: pinned ? "pin.slash" : "pin") {
                workspace.pins.toggle(item.id)
            }
            .tint(.teal)
        }
    }

    static func age(_ since: Date, _ now: Date) -> String {
        let seconds = Int(now.timeIntervalSince(since))
        switch seconds {
        case ..<60: return "now"
        case ..<3600: return "\(seconds / 60)m"
        case ..<86400: return "\(seconds / 3600)h"
        default: return "\(seconds / 86400)d"
        }
    }
}

/// He can take back what he closed.
private struct ClosedBar: View {
    let workspace: Workspace
    let item: Terminal

    var body: some View {
        HStack(spacing: 8) {
            Text("Closed “\(item.title)”").lineLimit(1).foregroundStyle(Color.strong)
            Spacer(minLength: 0)
            Button("Undo") { withAnimation { workspace.takeBack() } }
                .fontWeight(.semibold)
                .foregroundStyle(Color.action)
                .frame(minWidth: 44, minHeight: 44)
        }
        .font(.subheadline)
        .padding(.leading, 14)
        .padding(.trailing, 8)
        .background(Color.raised, in: .rect(cornerRadius: 12))
        .padding(.horizontal, 8)
    }
}

struct ProjectIcon: View {
    let project: String
    @ScaledMetric(relativeTo: .body) private var side: CGFloat = 20

    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let mark = ProjectMark(project)
        let symbol = mark.symbol
        let color = scheme == .dark ? mark.dark : mark.light
        Image(systemName: symbol)
            .resizable()
            .scaledToFit()
            .foregroundStyle(color)
            .frame(width: side, height: side)
            .accessibilityLabel(project)
    }
}

struct TaskActions: View {
    let workspace: Workspace
    let item: Terminal
    var body: some View {
        Button("New Task", systemImage: "plus") { workspace.compose(from: item) }
        let pinned = workspace.pins.contains(item.id)
        Button(pinned ? "Unpin" : "Pin", systemImage: pinned ? "pin.slash" : "pin") {
            workspace.pins.toggle(item.id)
        }
        if workspace.snoozes[item.id] != nil {
            Button("Wake", systemImage: "sunrise") { workspace.snoozes[item.id] = nil }
        } else {
            Button("Snooze for an hour", systemImage: "clock") { workspace.snooze(item) }
        }
        if workspace.closes(item) {
            Button("Close", systemImage: "xmark", role: .destructive) { withAnimation { workspace.close(item) } }
        }
    }
}
