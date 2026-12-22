import NIOSSH
import SwiftUI

struct Terminal: Identifiable, Hashable {
    let id: String
    var server: UUID?
    var block: String?
    var session, window, repository: String?
    let host: String
    let project: String
    let title: String
    let topic: String
    let state: State
    let parent: String?

    nonisolated enum State: String, Codable {
        case waiting, ready, running
    }
}

enum Group: String, CaseIterable {
    case pinned = "Pinned"
    case waiting = "Needs you"
    case ready = "Ready"
    case running = "Running"
    case snoozed = "Snoozed"
}

@Observable
final class Workspace {
    let composer: TaskDraft
    private var opening: (server: UUID, reply: LaunchResult)?
    var terminals: [Terminal] = []
    var selection: Terminal.ID? {
        didSet {
            if selection != oldValue {
                opening = nil
                awaiting.removeAll()
                show()
            }
        }
    }
    var pins: Set<String> = [] { didSet { if !isSample { defaults.set(Array(pins), forKey: "pins") } } }
    var snoozes: [String: Date] = [:] { didSet { if !isSample { defaults.set(snoozes, forKey: "snoozes") } } }
    var compact: Set<Group> = [.pinned]
    var expanded: Set<String> = []
    var drafts: [String: String] = [:]
    var query = ""
    var frame: Snapshot?
    var status: [UUID: Status] = [:]
    var servers: [Server] = []
    var isSample = false
    var error: String?
    var pending: [UUID: Request] = [:]
    @ObservationIgnored private var links: [UUID: Connection] = [:]
    @ObservationIgnored private var workers: [UUID: Task<Void, Never>] = [:]
    @ObservationIgnored private var awaiting: Set<UUID> = []
    @ObservationIgnored private var generation = UUID()
    @ObservationIgnored private let defaults: UserDefaults

    enum Status: String {
        case connecting = "Connecting"
        case online = "Online"
        case offline = "Offline"
    }

    init(defaults: UserDefaults = .standard, draftDirectory: URL? = nil) {
        composer = TaskDraft(directory: draftDirectory)
        self.defaults = defaults
        self.pins = Set(defaults.stringArray(forKey: "pins") ?? [])
        self.snoozes = defaults.dictionary(forKey: "snoozes") as? [String: Date] ?? [:]
        if let data = defaults.data(forKey: "servers") {
            servers = (try? JSONDecoder().decode([Server].self, from: data)) ?? []
        }
        updateHosts()
        forgetRemovedHost()
    }

    private func updateHosts() {
        composer.hosts = servers.map { server in
            let unique = servers.filter { $0.address == server.address }.count == 1
            let label = unique ? server.address : "\(server.username)@\(server.address):\(server.port)"
            return .init(id: server.id, name: label)
        }
    }

    func add(_ server: Server) {
        servers.append(server)
        updateHosts()
        if composer.presented && composer.plan.host == nil { composer.plan.host = server.id }
        defaults.set(try? JSONEncoder().encode(servers), forKey: "servers")
        connect()
    }

    func remove(_ server: Server) {
        servers.removeAll { $0.id == server.id }
        composer.forget(server.id)
        updateHosts()
        if selected?.server == server.id { selection = nil }
        let prefix = server.id.uuidString + "/"
        pins = pins.filter { !$0.hasPrefix(prefix) }
        snoozes = snoozes.filter { !$0.key.hasPrefix(prefix) }
        drafts = drafts.filter { !$0.key.hasPrefix(prefix) }
        expanded = expanded.filter { !$0.hasPrefix(prefix) }
        terminals.removeAll { $0.server == server.id }
        defaults.set(try? JSONEncoder().encode(servers), forKey: "servers")
        connect()
    }

    func disconnect() {
        generation = UUID()
        opening = nil
        composer.disconnect()
        workers.values.forEach { $0.cancel() }
        links.values.forEach { $0.disconnect() }
        workers.removeAll()
        links.removeAll()
        status.removeAll()
        awaiting.removeAll()
        frame = nil
        if !pending.isEmpty { error = "Check the terminal before sending again." }
        pending.removeAll()
    }

    private func forgetRemovedHost() {
        if let host = composer.plan.host, !servers.contains(where: { $0.id == host }) {
            composer.forget(host)
        }
    }

    func resume() {
        if composer.unreadable {
            composer.restore()
            forgetRemovedHost()
        }
        if workers.isEmpty { connect() }
    }

    func connect() {
        disconnect()
        guard !isSample, !servers.isEmpty else { return }
        let key: NIOSSHPrivateKey
        do { key = try Identity.load() } catch {
            self.error = Identity.message(for: error)
            return
        }
        for server in servers {
            status[server.id] = .connecting
            workers[server.id] = Task { [generation] in
                do {
                    let link = try await Connection.connect(to: server, identity: key)
                    defer { link.disconnect() }
                    guard generation == self.generation else { return }
                    links[server.id] = link
                    link.read()
                    for try await batch in link.batches {
                        guard generation == self.generation else { return }
                        for event in batch { handle(event, from: server) }
                        link.read()
                    }
                } catch {
                    guard generation == self.generation else { return }
                }
                guard generation == self.generation else { return }
                links[server.id] = nil
                composer.capability(nil, for: server.id)
                status[server.id] = .offline
                if selected?.server == server.id { frame = nil }
                if pending.removeValue(forKey: server.id) != nil {
                    error = "Check the terminal before sending again."
                }
            }
        }
    }

    func handle(_ event: Event, from server: Server) {
        func identity(_ block: String) -> String { server.id.uuidString + "/" + block }
        switch event {
        case .inventory(let online, let tasks, let complete, let epoch):
            let selectedServerChanged = composer.capability(online ? epoch : nil, for: server.id)
            guard online else {
                status[server.id] = .offline
                if selected?.server == server.id { frame = nil }
                return
            }
            let previous = selected
            if previous?.server == server.id && status[server.id] != .online { awaiting.insert(server.id) }
            status[server.id] = .online
            if selectedServerChanged { loadProjects() }
            let list = tasks.map { entry in
                Terminal(id: identity(entry.id), server: server.id, block: entry.id,
                         session: entry.session, window: entry.window, repository: entry.repository,
                         host: server.address, project: entry.project, title: entry.title,
                         topic: entry.topic, state: entry.state, parent: entry.parent.map(identity))
            }
            terminals = terminals.filter { $0.server != server.id } + list
            if openStartedTask() { return }
            guard let previous, previous.server == server.id else { return }
            if selected == nil {
                // During discovery, keep a restored selection until its session has loaded.
                if complete { selection = nil }
                else { terminals.append(previous) }
            } else if awaiting.remove(server.id) != nil {
                show()
            }
        case .projects(let epoch, let catalog):
            composer.receive(catalog, epoch: epoch, server: server.id)
        case .started(let reply):
            if composer.finish(reply, from: server.id) {
                opening = (server.id, reply)
                if reply.warning == true { error = "Task started with a warning. Check the worktree." }
                if !openStartedTask() {
                    Task {
                        do { try await Task.sleep(for: .seconds(8)) } catch { return }
                        openingTimedOut(reply.start)
                    }
                }
            }
        case .frame(let snapshot):
            if status[server.id] == .online && selected?.server == server.id && selected?.block == snapshot.target.id {
                frame = snapshot
            }
        case .paused:
            if selected?.server == server.id { frame = nil }
        case .result(let block, let accepted):
            guard let request = pending[server.id], request.target?.id == block else { return }
            pending[server.id] = nil
            if !accepted {
                error = "Check the terminal before sending again."
            } else if let text = request.text, drafts[identity(block)] == text {
                drafts[identity(block)] = nil
            }
        }
    }

    func openingTimedOut(_ start: UUID) {
        guard opening?.reply.start == start else { return }
        opening = nil
        if error == nil { error = "Task started. Check Tasks for its terminal." }
    }

    private func openStartedTask() -> Bool {
        guard let opening, let task = terminals.first(where: {
            $0.server == opening.server && $0.session == opening.reply.session && $0.window == opening.reply.window
        }) else { return false }
        self.opening = nil
        query = ""
        selection = task.id
        return true
    }

    func compose(from item: Terminal? = nil) {
        opening = nil
        composer.compose(from: item)
        loadProjects()
    }

    func loadProjects() {
        guard let host = composer.plan.host, let link = links[host], let request = composer.read(host) else { return }
        link.send(request)
    }

    func startTask() {
        #if DEBUG && targetEnvironment(simulator)
        if isSample {
            error = "The sample can’t start tasks."
            composer.presented = false
            return
        }
        #endif
        guard let server = composer.plan.host, let link = links[server],
              let request = composer.start(on: server) else { return }
        let id = request.launch.id
        link.sendLine(request.line)
        Task {
            do { try await Task.sleep(for: .seconds(45)) } catch { return }
            guard composer.starting == id else { return }
            _ = composer.finish(LaunchResult(start: id, result: .unknown), from: server)
        }
    }

    private func show() {
        #if DEBUG && targetEnvironment(simulator)
        if isSample {
            frame = selection == "export" ? Self.calendar : nil
            return
        }
        #endif
        frame = nil
        for (id, link) in links {
            let block = selected?.server == id ? selected?.block : nil
            link.send(.init(op: .show, id: block))
        }
    }

    func scroll(_ item: Terminal, older: Bool) {
        guard let server = item.server, let link = links[server], let target = frame?.target,
              selected?.id == item.id, target.id == item.block else { return }
        link.send(Request(op: .scroll, target: target, older: older))
    }

    func sendVoice(_ audio: Data, to item: Terminal, target: Target, agent: UInt64) {
        guard let server = item.server, let link = links[server], pending[server] == nil,
              selected?.id == item.id, frame?.target == target, target.id == item.block,
              frame?.voice == agent else {
            error = "The terminal changed. We couldn't send your recording."
            return
        }
        let request = Request(op: .voice, target: target, audio: audio, agent: agent)
        guard let line = request.line else {
            error = "This recording is too large to send."
            return
        }
        pending[server] = request
        link.sendLine(line)
    }

    func send(_ item: Terminal, key: TerminalKey? = nil) {
        guard let server = item.server, let link = links[server], let target = frame?.target,
              selected?.id == item.id, target.id == item.block, pending[server] == nil else { return }
        let text = drafts[item.id] ?? ""
        guard key != nil || !text.isEmpty else { return }
        guard key != nil || text.utf8.count <= 16 * 1024 else {
            error = "Shorten the reply to 16 KB or less."
            return
        }
        let request = Request(op: key == nil ? .send : .key, target: target,
                              text: key == nil ? text : nil, key: key)
        pending[server] = request
        link.send(request)
    }

    var selected: Terminal? { terminals.first { $0.id == selection } }

    func group(for item: Terminal) -> Group {
        if snoozes[item.id] != nil { return .snoozed }
        if pins.contains(item.id) { return .pinned }
        switch item.state {
        case .ready: return .ready
        case .waiting: return .waiting
        case .running: return .running
        }
    }

    func children(of item: Terminal) -> [Terminal] {
        terminals.filter { $0.parent == item.id && nests($0, under: item) }
    }

    // Only fold one level. A child that needs an answer always gets its own row.
    private func nests(_ child: Terminal, under parent: Terminal) -> Bool {
        parent.parent == nil && snoozes[parent.id] == nil && child.state != .waiting &&
            !pins.contains(child.id) && snoozes[child.id] == nil
    }

    func rows(in group: Group) -> [Terminal] {
        terminals.filter { item in
            guard self.group(for: item) == group else { return false }
            if !query.isEmpty {
                return [item.title, item.topic, item.project, item.host]
                    .contains { $0.localizedStandardContains(query) }
            }
            if let parent = item.parent {
                return !terminals.contains { $0.id == parent && nests(item, under: $0) }
            }
            return true
        }
    }
}

extension Set {
    mutating func toggle(_ value: Element) {
        if !insert(value).inserted { remove(value) }
    }
}
