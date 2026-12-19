import SwiftUI

@main
struct RexRune: App {
    @Environment(\.scenePhase) private var phase
    @State private var workspace = Workspace()

    init() {
        #if DEBUG && targetEnvironment(simulator)
        if CommandLine.arguments.contains("-sample") {
            let fixture = Workspace()
            fixture.loadSample()
            _workspace = State(initialValue: fixture)
        }
        #endif
    }

    var body: some Scene {
        WindowGroup {
            RootView(workspace: workspace)
        }
        .onChange(of: phase, initial: true) { _, phase in
            if phase == .active { workspace.resume() }
            if phase == .background { workspace.disconnect() }
        }
    }
}

struct RootView: View {
    @State private var servers = false
    @State private var columns: NavigationSplitViewVisibility = .all
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.colorScheme) private var scheme
    @Bindable var workspace: Workspace

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            Sidebar(workspace: workspace, split: width == .regular)
                .overlay {
                    if workspace.terminals.isEmpty {
                        if workspace.servers.isEmpty {
                            ContentUnavailableView {
                                Label("Connect to Rex", systemImage: "terminal")
                            } actions: {
                                Button("Add server") { servers = true }
                            }
                        } else if workspace.status.values.contains(.connecting) {
                            ProgressView("Connecting")
                        } else {
                            ContentUnavailableView {
                                if workspace.status.values.contains(.offline) {
                                    Label("Connection unavailable", systemImage: "wifi.slash")
                                } else {
                                    Label("No tasks", systemImage: "terminal")
                                }
                            } description: {
                                if workspace.status.values.contains(.offline) {
                                    Text("Check the network, server key and access for this device.")
                                }
                            } actions: {
                                Button("Check servers") { servers = true }
                            }
                        }
                    }
                }
                .toolbar {
                    if !workspace.isSample {
                        Button("Servers", systemImage: "server.rack") { servers = true }
                    }
                }
                .navigationTitle("Tasks")
                .navigationBarTitleDisplayMode(.inline)
        } detail: {
            if let item = workspace.selected {
                TerminalView(workspace: workspace, item: item,
                             showingTasks: width == .regular && columns != .detailOnly)
            } else {
                ContentUnavailableView("Choose a task", systemImage: "terminal")
            }
        }
        .navigationSplitViewStyle(.prominentDetail)
        .onChange(of: workspace.selection) { _, selection in
            columns = selection == nil ? .all : .detailOnly
        }
        .onChange(of: width) {
            columns = workspace.selection == nil ? .all : .detailOnly
        }
        .sheet(isPresented: $servers) { Servers(workspace: workspace) }
        .alert("Rex Rune", isPresented: Binding(get: { workspace.error != nil },
                                                         set: { if !$0 { workspace.error = nil } })) {
            Button("OK") { workspace.error = nil }
        } message: {
            Text(workspace.error ?? "")
        }
        .tint(scheme == .light && workspace.selection != nil ? Color(rgb: 0x00736c) : .teal)
        .task(id: workspace.snoozes.values.min()) {
            guard let next = workspace.snoozes.values.min() else { return }
            do { try await Task.sleep(for: .seconds(max(0, next.timeIntervalSinceNow))) } catch { return }
            workspace.snoozes = workspace.snoozes.filter { $0.value > .now }
        }
    }
}
