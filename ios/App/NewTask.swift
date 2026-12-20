import SwiftUI

struct NewTask: View {
    @Bindable var workspace: Workspace
    @Bindable var draft: TaskDraft
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var servers = false
    @FocusState private var entering: Bool
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        NavigationStack {
            GeometryReader { space in
                ScrollView {
                    VStack(alignment: .leading, spacing: 8) {
                        if !typeSize.isAccessibilitySize { project }
                        task
                        if typeSize.isAccessibilitySize { project }
                        status.font(.subheadline)
                        Divider()
                        controls
                    }
                    .frame(minHeight: space.size.height)
                }
                .scrollBounceBehavior(.basedOnSize)
                .scrollDismissesKeyboard(.interactively)
            }
            .disabled(draft.starting != nil || draft.unreadable)
            .padding(.horizontal, 16)
            .padding(.bottom, 8)
            .navigationDestination(isPresented: $draft.choosingProject) { ProjectList(draft: draft) }
            .navigationTitle("New Task")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                        .disabled(draft.starting != nil)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Start") { workspace.startTask() }
                        .buttonStyle(.borderedProminent)
                        .tint(Color(rgb: 0x00736c))
                        .disabled(!draft.ready)
                }
            }
            .onAppear {
                entering = !draft.plan.unconfirmed && !draft.unreadable
                workspace.loadProjects()
            }
        }
        .interactiveDismissDisabled(draft.starting != nil)
        .sheet(isPresented: $servers) { Servers(workspace: workspace) }
        .tint(scheme == .dark ? .teal : Color(rgb: 0x00736c))
        .onChange(of: draft.plan.host) {
            draft.notice = nil
            workspace.loadProjects()
        }
        .onChange(of: draft.plan) { draft.tooLong = false }
        .task(id: draft.plan) {
            do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
            draft.save()
        }
        .onDisappear { draft.save() }
    }

    private var project: some View {
        Button {
            draft.choosingProject = true
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                if let project = draft.plan.project {
                    ProjectGlyph(project: project, style: .headline)
                    Text(project).multilineTextAlignment(.leading)
                } else {
                    Image(systemName: "folder")
                    Text("Choose project")
                }
                Image(systemName: "chevron.down").font(.caption.bold())
            }
            .font(.headline)
            .foregroundStyle(.primary)
            .frame(minHeight: 44)
        }
        .disabled(draft.catalog == nil || draft.plan.unconfirmed)
    }

    private var task: some View {
        TextField("Task", text: $draft.plan.task,
                  prompt: Text("What should we work on?").foregroundStyle(Color.primary.opacity(0.65)),
                  axis: .vertical)
            .font(.title3)
            .lineLimit(1...(typeSize.isAccessibilitySize ? 3 : 6))
            .disabled(draft.plan.unconfirmed)
            .focused($entering)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .contentShape(Rectangle())
            .onTapGesture { entering = true }
    }

    private var controls: some View {
        SwiftUI.Group {
            if typeSize.isAccessibilitySize {
                VStack(alignment: .leading) {
                    server
                    agent
                    effort
                }
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 22) {
                        server
                        agent
                        effort
                    }
                    VStack(alignment: .leading, spacing: 0) {
                        server
                        HStack(spacing: 22) { agent; effort }
                    }
                }
            }
        }
        .disabled(draft.plan.unconfirmed)
        .font(.subheadline.weight(.medium))
        .foregroundStyle(.primary)
    }

    @ViewBuilder private var status: some View {
        if draft.starting != nil {
            ProgressView("Starting task")
        } else if draft.unreadable {
            Text("Unlock the device and reopen the app to read your draft.")
        } else if draft.savingFailed {
            Text("Couldn’t save this draft. Free up space or unlock the device.")
        } else if draft.plan.unconfirmed {
            VStack(alignment: .leading) {
                Text("We couldn’t confirm the start. Check Tasks before trying again.")
                Button("I checked Tasks") {
                    draft.plan.unconfirmed = false
                    entering = true
                    draft.save()
                    workspace.loadProjects()
                }
                .frame(minHeight: 44)
            }
        } else if draft.tooLong {
            Text("Shorten the task to fit the 128 KB message limit.")
        } else if let notice = draft.notice {
            Text(notice)
            Button("Reload projects") {
                draft.notice = nil
                workspace.loadProjects()
            }
        } else if let host = draft.plan.host {
            if let catalog = draft.catalog {
                if catalog.agents.isEmpty {
                    Text("No harnesses are available on this server.")
                } else if !catalog.agents.contains(draft.plan.harness) {
                    Text("Choose an available harness.")
                } else if let project = draft.plan.project, !catalog.choices.contains(project) {
                    Text("This server doesn’t have that project.")
                }
            } else if workspace.status[host] == .offline {
                HStack {
                    Text("Server offline")
                    Button("Reconnect") { workspace.connect() }.frame(minHeight: 44)
                }
            } else if workspace.status[host] == .connecting {
                ProgressView("Connecting")
            } else if case .loading = draft.listings[host] {
                ProgressView("Loading projects")
            } else if case .failed = draft.listings[host] {
                HStack {
                    Text("Couldn’t load projects.")
                    Button("Try again") {
                        draft.listings[host] = nil
                        workspace.loadProjects()
                    }.frame(minHeight: 44)
                }
            } else {
                Text("New tasks aren’t available on this server.")
            }
        } else if draft.hosts.isEmpty {
            Button("Add server") { servers = true }.frame(minHeight: 44)
        } else {
            Text("Choose a server to see its projects.")
        }
    }

    private var server: some View {
        Menu {
            Picker("Server", selection: $draft.plan.host) {
                if draft.plan.host == nil { Text("Choose server").tag(UUID?.none).disabled(true) }
                ForEach(draft.hosts) { host in Text(host.name).tag(Optional(host.id)) }
            }
        } label: {
            option(draft.hostName, symbol: "server.rack")
        }
        .accessibilityLabel("Server, \(draft.hostName)")
        .disabled(draft.hosts.isEmpty)
    }

    private var agent: some View {
        Menu {
            Picker("Harness", selection: $draft.plan.harness) {
                if draft.catalog?.agents.contains(draft.plan.harness) != true {
                    Text(draft.plan.harness.title).tag(draft.plan.harness).disabled(true)
                }
                ForEach(draft.catalog?.agents ?? [], id: \.self) { agent in Text(agent.title).tag(agent) }
            }
        } label: {
            option(draft.plan.harness.title, symbol: "terminal")
        }
        .accessibilityLabel("Harness, \(draft.plan.harness.title)")
        .disabled(draft.catalog?.agents.isEmpty != false)
    }

    @ViewBuilder private var effort: some View {
        if draft.plan.harness == .codex && draft.catalog?.codexEffort == true {
            Menu {
                Picker("Effort", selection: $draft.plan.effort) {
                    ForEach(Effort.allCases, id: \.self) { level in Text(level.title).tag(level) }
                }
            } label: {
                option(draft.plan.effort.title, symbol: "slider.horizontal.3")
            }
            .accessibilityLabel("Effort, \(draft.plan.effort.title)")
        }
    }

    private func option(_ value: String, symbol: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: symbol).foregroundStyle(Color.primary.opacity(0.65))
            Text(value)
        }
        .frame(minHeight: 44)
        .multilineTextAlignment(.leading)
    }
}

private struct ProjectGlyph: View {
    let project: String
    let style: UIFont.TextStyle

    var body: some View {
        let halfCap = UIFont.preferredFont(forTextStyle: style).capHeight / 2
        ProjectIcon(project: String(project.split(separator: "/").last ?? ""))
            .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + halfCap }
    }
}

private struct ProjectList: View {
    @Bindable var draft: TaskDraft
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let all = draft.catalog?.choices ?? []
        let recent = query.isEmpty ? draft.plan.recents.filter {
            $0.server == draft.plan.host && all.contains($0.project)
        }.map(\.project) : []
        List {
            if !recent.isEmpty {
                Section("Recent") { rows(recent) }
            }
            Section("Projects") {
                rows(all.filter { !recent.contains($0) && (query.isEmpty || $0.localizedStandardContains(query)) })
            }
        }
        .navigationTitle("Project")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, prompt: "Find a project")
    }

    private func rows(_ projects: [String]) -> some View {
        ForEach(projects, id: \.self) { project in
            Button {
                draft.context = nil
                draft.plan.project = project
                dismiss()
            } label: {
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    ProjectGlyph(project: project, style: .body)
                    Text(project).foregroundStyle(.primary).multilineTextAlignment(.leading)
                    Spacer()
                    if project == draft.plan.project { Image(systemName: "checkmark") }
                }
                .frame(minHeight: 44)
            }
        }
    }
}
