import SwiftUI

struct Sidebar: View {
    @Bindable var workspace: Workspace
    @Environment(\.dynamicTypeSize) private var size

    let split: Bool
    @State private var searching = false
    @FocusState private var focusSearch: Bool

    var body: some View {
        List(selection: $workspace.selection) {
            ForEach(Group.allCases, id: \.self) { group in
                let rows = workspace.rows(in: group)
                if !rows.isEmpty {
                    Section {
                        ForEach(rows) { item in
                            let children = workspace.query.isEmpty ? workspace.children(of: item) : []
                            row(item, group: group, hasChildren: !children.isEmpty)
                            if workspace.expanded.contains(item.id) {
                                ForEach(children) { child in
                                    row(child, group: group, nested: true)
                                }
                            }
                        }
                    } header: {
                        Button {
                            workspace.compact.toggle(group)
                        } label: {
                            HStack {
                                Text(group.rawValue)
                                Spacer()
                                Image(systemName: workspace.compact.contains(group)
                                      ? "arrow.up.and.down.text.horizontal" : "line.3.horizontal.decrease")
                                    .font(.caption.weight(.semibold))
                                    .frame(width: split ? 32 : 28)
                                    .accessibilityLabel(workspace.compact.contains(group) ? "Show topics" : "Hide topics")
                            }
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(group == .waiting ? Color(uiColor: .systemRed) : Color.secondary)
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .textCase(nil)
                        .listRowInsets(.init(top: 0, leading: 20, bottom: 0, trailing: 20))
                        .padding(.leading, split ? 4 : 0)
                    }
                }
            }
        }
        .listStyle(.sidebar)
        .listSectionSpacing(.compact)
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
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .focused($focusSearch)
                    Button("Close search", systemImage: "xmark.circle.fill") {
                        searching = false
                        workspace.query = ""
                    }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                }
                .padding(.horizontal)
                .background(.background)
            }
        }
        .overlay {
            if !workspace.query.isEmpty && Group.allCases.allSatisfy({ workspace.rows(in: $0).isEmpty }) {
                ContentUnavailableView.search(text: workspace.query)
            }
        }
    }

    private func row(_ item: Terminal, group: Group, hasChildren: Bool = false,
                     nested: Bool = false) -> some View {
        let compact = nested || workspace.compact.contains(group)
        return HStack(alignment: .top, spacing: 0) {
            VStack(alignment: .leading, spacing: 5) {
                HStack(spacing: 10) {
                    if nested {
                        Image(systemName: "arrow.turn.down.right")
                            .foregroundStyle(.secondary)
                    } else if compact {
                        ProjectIcon(project: item.project)
                    }
                    Text(item.title)
                        .font(compact ? .subheadline.weight(.medium) : .headline)
                        .lineLimit(size.isAccessibilitySize ? nil : compact ? 1 : 2)
                }
                if !compact {
                    HStack(spacing: 10) {
                        ProjectIcon(project: item.project)
                        Text(item.topic)
                            .font(.subheadline)
                            .foregroundStyle(.primary.opacity(0.68))
                            .lineLimit(2)
                    }
                }
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            if hasChildren {
                Button {
                    workspace.expanded.toggle(item.id)
                } label: {
                    Image(systemName: workspace.expanded.contains(item.id) ? "chevron.down" : "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("Subthreads")
            }
        }
        .padding(.leading, nested ? 16 : 0)
        .padding(.vertical, compact ? 0 : 10)
        .contentShape(Rectangle())
        .tag(item.id)
        .listRowInsets(EdgeInsets(top: 2, leading: 20, bottom: 2, trailing: 20))
        .contextMenu {
            TaskActions(workspace: workspace, item: item)
        }
        .accessibilityHint(item.project)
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
            Button("Snooze for an hour", systemImage: "clock") {
                workspace.snoozes[item.id] = .now.addingTimeInterval(3600)
            }
        }
    }
}
