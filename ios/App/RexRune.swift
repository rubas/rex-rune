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
            if phase == .active {
                workspace.resume()
                Task { await Drops.shared.flush() }
            }
            if phase != .active && workspace.composer.presented { workspace.composer.save() }
            if phase == .background { workspace.rest() }
        }
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    static let workspace: Workspace = {
        #if DEBUG && targetEnvironment(simulator)
        if CommandLine.arguments.contains("-sample") {
            let workspace = Workspace()
            workspace.loadSample()
            workspace.arrive()
            if let status = UserDefaults.standard.string(forKey: "status").flatMap(Workspace.Status.init) {
                for host in workspace.composer.hosts { workspace.status[host.id] = status }
            }
            if let id = UserDefaults.standard.string(forKey: "open"),
               let item = workspace.terminals.first(where: { $0.id == id }) { workspace.open(item) }
            return workspace
        }
        #endif
        return Workspace(draftDirectory: URL.applicationSupportDirectory.appending(path: "NewTask"))
    }()

    func application(_: UIApplication, didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        WatchLink.shared.activate()
        #if DEBUG && targetEnvironment(simulator)
        if let state = UserDefaults.standard.string(forKey: "drop") {
            if state == "recording" { Recorder.shared.pretend() } else { Drops.shared.presented = true }
            if state == "sent" { Drops.shared.pretend(.sent) }
            if state == "offline" { Drops.shared.pretend(.offline) }
        }
        #endif
        return true
    }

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
        // A recording that the Action button started has no scene yet.
        open(options.urlContexts)
    }

    func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) { open(contexts) }

    /// He tapped the Live Activity of his recording.
    private func open(_ contexts: Set<UIOpenURLContext>) {
        guard contexts.contains(where: { $0.url == DropActivity.send }), Recorder.shared.started != nil else { return }
        Drops.shared.presented = true
        Task { await Drops.shared.send() }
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
    @State private var columns: NavigationSplitViewVisibility = .all
    @Environment(\.scenePhase) private var phase
    @Environment(\.horizontalSizeClass) private var width
    @Bindable var workspace: Workspace

    var body: some View {
        @Bindable var draft = workspace.composer
        @Bindable var drops = Drops.shared
        SwiftUI.Group {
            if width == .regular {
                NavigationSplitView(columnVisibility: $columns) {
                    tasks(Sidebar(workspace: workspace, split: true))
                        // Leaves the terminal nearly 70 columns on the unfolded iPhone Duo.
                        .navigationSplitViewColumnWidth(290)
                } detail: {
                    if let item = workspace.selected {
                        TerminalView(workspace: workspace, item: item)
                    } else {
                        ContentUnavailableView("Choose a task", systemImage: "terminal")
                            .background(Color.canvas.ignoresSafeArea())
                    }
                }
                .navigationSplitViewStyle(.balanced)
            } else {
                NavigationStack { tasks(Home(workspace: workspace)) }
            }
        }
        .onChange(of: width, initial: true) { _, width in workspace.wide = width == .regular }
        .sheet(isPresented: Binding(get: { !workspace.showsServers && draft.presented },
                                    set: { draft.presented = $0 })) {
            NewTask(workspace: workspace, draft: draft)
        }
        .sheet(isPresented: $workspace.showsServers) {
            // Present over the server editor so its unsaved fields stay alive.
            Servers(workspace: workspace)
                .sheet(isPresented: $draft.presented) { NewTask(workspace: workspace, draft: draft) }
        }
        .fullScreenCover(isPresented: $drops.presented) { DropScreen(drops: drops) }
        // A button can start a recording outside the app. In here he has to see that it still runs.
        .onChange(of: phase == .active && Recorder.shared.started != nil, initial: true) { _, visible in
            if visible { drops.presented = true }
        }
        .alert("Rex Rune", isPresented: Binding(get: { workspace.error != nil },
                                                         set: { if !$0 { workspace.error = nil } })) {
            Button("OK") { workspace.error = nil }
        } message: {
            Text(workspace.error ?? "")
        }
        .tint(.action)
        .preferredColorScheme(.dark)
        .task(id: workspace.snoozes.values.min()) {
            guard let next = workspace.snoozes.values.min() else { return }
            do { try await Task.sleep(for: .seconds(max(0, next.timeIntervalSinceNow))) } catch { return }
            workspace.snoozes = workspace.snoozes.filter { $0.value > .now }
        }
    }

    private func tasks(_ list: some View) -> some View {
        list
            .overlay {
                if workspace.terminals.isEmpty {
                    if workspace.servers.isEmpty {
                        ContentUnavailableView {
                            Label("Connect to Rex", systemImage: "terminal")
                        } actions: {
                            Button("Add server") { workspace.showsServers = true }
                        }
                    } else if !workspace.arriving.isEmpty
                                || workspace.status.values.contains(where: { $0 == .connecting || $0 == .reconnecting }) {
                        ProgressView("Connecting")
                    } else {
                        ContentUnavailableView {
                            if workspace.status.values.contains(where: \.isDown) {
                                Label("Connection unavailable", systemImage: "wifi.slash")
                            } else {
                                Label("No tasks", systemImage: "terminal")
                            }
                        } description: {
                            if workspace.status.values.contains(where: \.isDown) {
                                Text("Check the network, server key and access for this device.")
                            }
                        } actions: {
                            Button("Check servers") { workspace.showsServers = true }
                        }
                    }
                }
            }
            .toolbar {
                Button("New Task", systemImage: "plus") { workspace.compose() }
                // Folded, the list has it beside its counters.
                if width == .regular {
                    Button("Servers", systemImage: "server.rack") { workspace.showsServers = true }
                }
            }
            .navigationTitle("")
            .navigationBarTitleDisplayMode(.inline)
    }
}
