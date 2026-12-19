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
                .tint(.teal)
        }
        .onChange(of: phase, initial: true) { _, phase in
            if phase == .active { workspace.resume() }
            if phase == .background { workspace.disconnect() }
        }
    }
}

struct RootView: View {
    @State private var servers = false
    @Environment(\.horizontalSizeClass) private var width
    @Bindable var workspace: Workspace

    var body: some View {
        NavigationSplitView {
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
                TerminalView(workspace: workspace, item: item)
            } else {
                ContentUnavailableView("Choose a task", systemImage: "terminal")
            }
        }
        .navigationSplitViewStyle(.balanced)
        .sheet(isPresented: $servers) { Servers(workspace: workspace) }
        .alert("Rex Rune", isPresented: Binding(get: { workspace.error != nil },
                                                         set: { if !$0 { workspace.error = nil } })) {
            Button("OK") { workspace.error = nil }
        } message: {
            Text(workspace.error ?? "")
        }
        .task(id: workspace.snoozes.values.min()) {
            guard let next = workspace.snoozes.values.min() else { return }
            do { try await Task.sleep(for: .seconds(max(0, next.timeIntervalSinceNow))) } catch { return }
            workspace.snoozes = workspace.snoozes.filter { $0.value > .now }
        }
    }
}
