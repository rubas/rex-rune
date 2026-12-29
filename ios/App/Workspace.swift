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
    var question: Question?
    var watching = false
    var since: Date?
    /// Whether an agent reads what he sends, and whether it can take a voice note.
    var agent = false
    var voice = false
    /// Whether the agent works, also while its question is open.
    var works = false
    /// Whether he started it by voice, from the record button.
    var spoken = false

    nonisolated enum State: String, Codable {
        case waiting, ready, running
    }
}

enum Group: String, CaseIterable {
    case waiting = "Needs you"
    case voice = "Voice notes"
    case pinned = "Pinned"
    case ready = "Ready"
    case running = "Running"
    case watching = "Watching"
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
                held = nil
                if selection == nil { full = false }
                show()
            }
        }
    }
    /// The last voice note the server took, until the list has its task.
    private(set) var starting: UUID?
    /// The tasks he had started by voice before that note.
    @ObservationIgnored private var heard: Set<Terminal.ID> = []
    /// The task he just answered. It keeps its place until he goes to another one.
    private(set) var held: Terminal.ID?
    var pins: Set<String> = [] { didSet { if !isSample { defaults.set(Array(pins), forKey: "pins") } } }
    var snoozes: [String: Date] = [:] { didSet { if !isSample { defaults.set(snoozes, forKey: "snoozes") } } }
    // The desktop keeps what works or only waits to one line each.
    var folded: Set<Group> = [.running, .watching, .snoozed] {
        didSet { if !isSample { defaults.set(folded.map(\.rawValue), forKey: "folded") } }
    }
    /// The size of the open terminal while it takes the phone's width.
    private(set) var grid: Grid?
    var fits = true {
        didSet {
            defaults.set(!fits, forKey: "desktopWidth")
            show()
        }
    }
    var file: RemoteFile?
    var showsServers = false
    private var shown: Terminal.ID?
    /// Whether the folded phone shows the terminal of the selected task, not the list.
    var full = false { didSet { if full != oldValue { show() } } }
    /// Folded, the phone goes on with the terminal that was beside the list.
    var wide = false {
        didSet {
            guard wide != oldValue else { return }
            arrive()
            full = selection != nil
        }
    }
    /// The servers whose tasks still load. The first question among them opens by itself. A later
    /// one never takes the list from under his thumb.
    var arriving: Set<UUID> = []
    /// Whether the terminal on the screen still has the lines of its last size.
    private var resizing = false
    static let changed = "The question changed, so we didn’t send your answer."
    /// The questions he answered here, and whether the agent had long enough to take the answer.
    private var answered: [Asked: Bool] = [:]
    private var api: [UUID: Int] = [:]
    @ObservationIgnored private var reads: [UUID: CheckedContinuation<Data?, Never>] = [:]
    var expanded: Set<String> = []
    var drafts: [String: String] = [:]
    var attached: [String: Attachments] = [:]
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
        if let saved = defaults.stringArray(forKey: "folded") {
            folded = Set(saved.compactMap(Group.init))
        }
        fits = !defaults.bool(forKey: "desktopWidth")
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
        attached = attached.filter { !$0.key.hasPrefix(prefix) }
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
        api.removeAll()
        reads.values.forEach { $0.resume(returning: nil) }
        reads.removeAll()
    }

    private func forgetRemovedHost() {
        if let host = composer.plan.host, !servers.contains(where: { $0.id == host }) {
            composer.forget(host)
        }
    }

    /// The server that takes voice notes, also right after iOS woke the app in the background.
    private(set) var dropServer: Server? {
        get { servers.first { $0.id.uuidString == defaults.string(forKey: "dropServer") } }
        set { defaults.set(newValue?.id.uuidString, forKey: "dropServer") }
    }

    /// The server took a voice note, and an agent there starts on it.
    func tookNote() {
        let note = UUID()
        starting = note
        heard = Set(terminals.filter(\.spoken).map(\.id))
        Task {
            // Long enough for a long recording. If nothing came by then, the row would only mislead.
            try? await Task.sleep(for: .seconds(90))
            if starting == note { starting = nil }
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
        guard !isSample else { return }
        disconnect()
        guard !servers.isEmpty else { return }
        let key: NIOSSHPrivateKey
        do { key = try Identity.terminals.load() } catch {
            self.error = Identity.message(for: error)
            return
        }
        arriving = Set(servers.map(\.id))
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
                        for event in batch.events { handle(event, from: server) }
                        // The bridge sends the next changes once these are on the screen.
                        if let took = batch.took { link.send(Request(op: .took, n: took)) }
                        link.read()
                    }
                } catch {
                    guard generation == self.generation else { return }
                }
                guard generation == self.generation else { return }
                links[server.id] = nil
                arriving.remove(server.id)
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
        case .file(let id, let bytes):
            reads.removeValue(forKey: id)?.resume(returning: bytes)
        case .inventory(let online, let tasks, let complete, let epoch, let version, let drops):
            defer { if toShow?.id != shown { show() } }
            api[server.id] = version
            let took = dropServer == server && status[server.id] == .online
            if drops, dropServer == nil { dropServer = server }
            if !drops, dropServer == server { dropServer = nil }
            if dropServer == server, !took { Task { await Drops.shared.flush() } }
            let selectedServerChanged = composer.capability(online ? epoch : nil, for: server.id)
            guard online else {
                status[server.id] = .offline
                arriving.remove(server.id)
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
                         topic: entry.topic, state: entry.state, parent: entry.parent.map(identity),
                         question: entry.question, watching: entry.watching == true,
                         since: entry.since.flatMap { try? Date($0, strategy: .iso8601) },
                         agent: entry.agent == true, voice: entry.voice == true, works: entry.works == true,
                         spoken: entry.spoken == true)
            }
            if starting != nil, server == dropServer,
               list.contains(where: { $0.spoken && !heard.contains($0.id) }) { starting = nil }
            // Each server keeps its place, or the list would change its order with every update.
            let later = servers.drop { $0.id != server.id }.dropFirst().map(\.id)
            terminals.removeAll { $0.server == server.id }
            terminals.insert(contentsOf: list, at: terminals.firstIndex { $0.server.map(later.contains) == true }
                             ?? terminals.endIndex)
            if openStartedTask() { return }
            if wide || !arriving.isEmpty { arrive() }
            if complete { arriving.remove(server.id) }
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
                resizing = false
            }
        case .dropped: break
        case .paused:
            if selected?.server == server.id { frame = nil }
        case .result(let block, let accepted, let changed):
            guard let request = pending[server.id], (request.target?.id ?? request.id) == block else { return }
            pending[server.id] = nil
            let id = identity(block)
            if !accepted {
                error = changed ? Self.changed
                    : "Check the terminal before sending again."
            } else {
                if let text = request.text, drafts[id] == text { drafts[id] = nil }
                if let files = request.files, attached[id]?.files == files { attached[id] = nil }
                if let question = request.question { finish(question, of: id) }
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
        open(task)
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

    /// The task whose terminal is on the screen.
    private var toShow: Terminal? { wide || full ? selected : nil }

    func open(_ item: Terminal) {
        selection = item.id
        full = true
    }

    /// Goes to the first question, unless he already chose a task.
    func arrive() {
        if selection == nil, let first = asking.first { open(first) }
    }

    private func show() {
        #if DEBUG && targetEnvironment(simulator)
        if isSample {
            shown = toShow?.id
            frame = selection.flatMap { sampleFrame($0) }
            resizing = false
            return
        }
        #endif
        let shown = toShow
        // A terminal that only changes its size keeps its lines until the new ones are here.
        if shown?.id != self.shown { frame = nil }
        self.shown = shown?.id
        for (id, link) in links {
            var request = Request(op: .show, id: shown?.server == id ? shown?.block : nil)
            if request.id != nil, let grid, fits, current(id) {
                request.cols = grid.cols
                request.rows = grid.rows
            }
            link.send(request)
        }
    }

    /// Bridges from before the phone's own width refuse a request with fields they don't know.
    private func current(_ server: UUID) -> Bool { api[server, default: 1] >= 2 }

    func fit(_ next: Grid) {
        guard next != grid else { return }
        grid = next
        guard fits else { return }
        resizing = frame != nil
        show()
    }

    /// Whether the lines on the screen are those of its size now.
    var settled: Bool { frame != nil && !resizing }

    /// Whether the open terminal has the phone's width, so nothing lies beyond its edge.
    var fitted: Bool {
        guard fits, let grid, let cols = frame?.cols,
              isSample || selected?.server.map(current) == true else { return false }
        return resizing || cols <= grid.cols
    }

    func scroll(_ item: Terminal, lines: Int) {
        guard let server = item.server, let link = links[server], let target = frame?.target,
              selected?.id == item.id, target.id == item.block, current(server) else { return }
        link.send(Request(op: .scroll, target: target, lines: lines))
    }

    private struct Asked: Hashable {
        let id: Terminal.ID
        let question: Question
    }

    func question(of item: Terminal) -> Question? {
        guard let question = item.question else { return nil }
        // It took his answer for something else if it still asks and doesn't work.
        guard let late = answered[Asked(id: item.id, question: question)] else { return question }
        return late && !item.works ? question : nil
    }

    func doubt(_ question: Question, of id: Terminal.ID) {
        answered[Asked(id: id, question: question)] = true
    }

    /// Everything that waits for an answer, in the order of the list.
    var asking: [Terminal] {
        askers.filter { waits($0) && $0.question != nil }
    }

    /// The groups that can hold a question.
    private var askers: [Terminal] {
        [Group.waiting, .voice].flatMap { families(in: $0) }.flatMap { [$0.root] + $0.children }
    }

    /// The questions before and after a task, round from the last to the first.
    func questions(around item: Terminal) -> (previous: Terminal, next: Terminal)? {
        let list = askers
        let start = list.firstIndex { $0.id == item.id } ?? list.endIndex
        let others = (list[start...] + list[..<start]).filter {
            $0.id != item.id && waits($0) && $0.question != nil
        }
        guard let next = others.first, let previous = others.last else { return nil }
        return (previous, next)
    }

    /// Whether a reply could go out now. An answer to a question needs no open terminal.
    func reaches(_ item: Terminal) -> Bool {
        if isSample { return true }
        guard let server = item.server, status[server] == .online, pending[server] == nil else { return false }
        return question(of: item) != nil || (selected?.id == item.id && frame?.target.id == item.block)
    }

    func choose(_ index: Int, of question: Question, for item: Terminal) {
        reply(to: item, with: "\(index + 1). \(question.choices[index])")
    }

    /// Sends one of the choices, or what he typed with its photos and voice note.
    func reply(to item: Terminal, with choice: String? = nil) {
        let text = choice ?? drafts[item.id] ?? ""
        let files = choice == nil ? attached[item.id]?.files : nil
        guard reaches(item), !text.isEmpty || files != nil,
              choice != nil || attached[item.id]?.loading ?? 0 == 0 else { return }
        guard text.utf8.count <= 16 * 1024 else {
            error = "Shorten the reply to 16 KB or less."
            return
        }
        let question = question(of: item)
        #if DEBUG && targetEnvironment(simulator)
        if isSample {
            if choice == nil { drafts[item.id] = nil; attached[item.id] = nil }
            if let question { finish(question, of: item.id) }
            return
        }
        #endif
        guard let server = item.server, let link = links[server] else { return }
        let request = Request(op: question == nil ? .send : .answer, target: question == nil ? frame?.target : nil,
                              id: question == nil ? nil : item.block, text: text, files: files, question: question)
        guard let line = request.line else {
            error = "Your reply is too large, so we didn’t send it. Everything is still here. Remove a photo."
            return
        }
        pending[server] = request
        link.sendLine(line)
    }

    /// He stays on the task and sees how the agent takes his answer.
    private func finish(_ question: Question, of id: Terminal.ID) {
        answered[Asked(id: id, question: question)] = false
        Task {
            try? await Task.sleep(for: .seconds(10))
            // The sample has no agent that takes the answer.
            if !isSample { doubt(question, of: id) }
        }
        if selection == id { held = id }
    }

    /// The tasks one tap away from an open terminal.
    var switcher: [Terminal] {
        let near = [Group.waiting, .voice, .pinned, .ready].flatMap { families(in: $0) }.flatMap { family in
            [family.root] + family.children.filter(stays)
        }
        return near + terminals.filter { item in item.id == selection && !near.contains { $0.id == item.id } }
    }

    func read(_ path: String, in folder: String?, of item: Terminal) async -> Data? {
        #if DEBUG && targetEnvironment(simulator)
        if isSample { return Self.samplePage }
        #endif
        guard let server = item.server, let link = links[server], current(server) else { return nil }
        let id = UUID()
        return await withCheckedContinuation { reply in
            reads[id] = reply
            link.send(Request(op: .read, path: path, folder: folder, file: id))
            Task {
                try? await Task.sleep(for: .seconds(30))
                reads.removeValue(forKey: id)?.resume(returning: nil)
            }
        }
    }

    func open(_ address: URL, from item: Terminal) -> OpenURLAction.Result {
        guard address.isFileURL else { return .systemAction }
        file = RemoteFile(item: item, path: address.path(percentEncoded: false))
        return .handled
    }

    func scroll(_ item: Terminal, older: Bool) {
        guard let server = item.server, let link = links[server], let target = frame?.target,
              selected?.id == item.id, target.id == item.block else { return }
        link.send(Request(op: .scroll, target: target, older: older))
    }

    func send(_ key: TerminalKey, to item: Terminal) {
        guard let server = item.server, let link = links[server], let target = frame?.target,
              selected?.id == item.id, target.id == item.block, pending[server] == nil else { return }
        let request = Request(op: .key, target: target, key: key)
        pending[server] = request
        link.send(request)
    }

    var selected: Terminal? { terminals.first { $0.id == selection } }

    /// A task with the subtasks that its agent opened. They stay together, as on the desktop.
    struct Family: Identifiable {
        let root: Terminal
        let children: [Terminal]
        var id: Terminal.ID { root.id }
    }

    func waits(_ item: Terminal) -> Bool {
        item.state == .waiting && snoozes[item.id] == nil && (item.question == nil || question(of: item) != nil)
    }

    func stays(_ item: Terminal) -> Bool { waits(item) || (item.id == held && snoozes[item.id] == nil) }

    private func group(for family: Family) -> Group {
        let all = [family.root] + family.children
        if snoozes[family.root.id] != nil { return .snoozed }
        let pinned = all.contains { pins.contains($0.id) }
        if family.root.spoken && !pinned { return .voice }
        // On a phone a pin never hides that something waits.
        if all.contains(where: stays) { return .waiting }
        if pinned { return .pinned }
        switch family.root.state {
        // He answered, and the agent hasn't said yet that it goes on.
        case .waiting: return .running
        case .ready: return .ready
        case .running: return family.root.watching ? .watching : .running
        }
    }

    private var families: [Family] {
        let ids = Set(terminals.map(\.id))
        let parents = Dictionary(terminals.map { ($0.id, $0.parent) }, uniquingKeysWith: { a, _ in a })
        func root(of item: Terminal) -> Terminal.ID {
            var id = item.id, seen: Set = [item.id]
            while let parent = parents[id] ?? nil, ids.contains(parent), seen.insert(parent).inserted { id = parent }
            return id
        }
        let members = Dictionary(grouping: terminals) { root(of: $0) }
        return terminals.compactMap { item in
            guard let family = members[item.id] else { return nil }
            let children = family.filter { $0.id != item.id }
            // What asks comes right below its task.
            return Family(root: item, children: children.filter(stays)
                          + children.filter { !stays($0) })
        }
    }

    func families(in group: Group) -> [Family] {
        families.filter { self.group(for: $0) == group }
    }

    var found: [Terminal] {
        terminals.filter { item in
            [item.title, item.topic, item.project, item.host].contains { $0.localizedStandardContains(query) }
        }
    }
}

extension Set {
    mutating func toggle(_ value: Element) {
        if !insert(value).inserted { remove(value) }
    }
}
