import SwiftUI

@main
struct RexRune: App {
    @Environment(\.scenePhase) private var phase
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let workspace = AppDelegate.workspace

    var body: some Scene {
        WindowGroup {
            RootView(workspace: workspace)
        }
        .onChange(of: phase, initial: true) { _, phase in
            if phase == .active { workspace.resume() }
            if phase != .active && workspace.composer.presented { workspace.composer.save() }
            if phase == .background { workspace.disconnect() }
        }
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    static let workspace: Workspace = {
        #if DEBUG && targetEnvironment(simulator)
        if CommandLine.arguments.contains("-sample") {
            let workspace = Workspace()
            workspace.loadSample()
            return workspace
        }
        #endif
        return Workspace(draftDirectory: URL.applicationSupportDirectory.appending(path: "NewTask"))
    }()

    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = TaskScene.self
        return configuration
    }
}

final class TaskScene: NSObject, UIWindowSceneDelegate {
    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        if let shortcut = options.shortcutItem { _ = open(shortcut) }
    }

    func windowScene(_ windowScene: UIWindowScene, performActionFor shortcutItem: UIApplicationShortcutItem,
                     completionHandler: @escaping (Bool) -> Void) {
        completionHandler(open(shortcutItem))
    }

    private func open(_ item: UIApplicationShortcutItem) -> Bool {
        guard item.type == "new-task" else { return false }
        AppDelegate.workspace.compose()
        return true
    }
}

struct RootView: View {
    @State private var servers = false
    @State private var columns: NavigationSplitViewVisibility = .all
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.colorScheme) private var scheme
    @Bindable var workspace: Workspace

    var body: some View {
        @Bindable var draft = workspace.composer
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
                    Button("New Task", systemImage: "plus") { workspace.compose() }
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
        .sheet(isPresented: Binding(get: { !servers && draft.presented },
                                    set: { draft.presented = $0 })) {
            NewTask(workspace: workspace, draft: draft)
        }
        .sheet(isPresented: $servers) {
            // Present over the server editor so its unsaved fields stay alive.
            Servers(workspace: workspace)
                .sheet(isPresented: $draft.presented) { NewTask(workspace: workspace, draft: draft) }
        }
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
