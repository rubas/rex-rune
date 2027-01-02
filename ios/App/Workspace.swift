import CryptoKit
import Network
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
    /// Whether its progress bar is paused.
    var paused = false
    /// When the result came that its agent left. Empty when the server doesn't say.
    var result: String?
    /// What goes on beside the result: "working" or "watching".
    var left: String?
    /// Whether he started it by voice.
    var spoken = false
    /// Whether he started it from a phone or his watch.
    var phone = false

    nonisolated enum State: String, Codable {
        case waiting, ready, running
    }

    static func identity(_ block: String, on server: Server) -> String { server.id.uuidString + "/" + block }
}

extension Terminal {
    init(_ entry: Entry, on server: Server) {
        self.init(id: Self.identity(entry.id, on: server), server: server.id, block: entry.id,
                  session: entry.session, window: entry.window, repository: entry.repository,
                  host: server.address, project: entry.project, title: entry.title,
                  topic: entry.topic, state: entry.state, parent: entry.parent.map { Self.identity($0, on: server) },
                  question: entry.question, watching: entry.watching == true,
                  since: entry.since.flatMap { try? Date($0, strategy: .iso8601) },
                  agent: entry.agent == true, voice: entry.voice == true, works: entry.works == true,
                  paused: entry.paused == true, result: entry.result,
                  left: entry.left, spoken: entry.spoken == true, phone: entry.phone == true)
    }
}

enum Group: String, CaseIterable {
    /// Also what he started on the go, in every state.
    case pinned = "Pinned"
    case waiting = "Needs you"
    case ready = "Ready"
    case running = "Running"
    case watching = "Watching"
    case snoozed = "Snoozed"
}

@Observable
final class Workspace {
    let composer: TaskDraft
    private var opening: (server: UUID, reply: LaunchResult)?
    var terminals: [Terminal] {
        closings.isEmpty ? listed : listed.filter { item in
            !closings.values.contains { !$0.undone && $0.ids.contains(item.id) }
        }
    }
    /// The same with what he just closed.
    var listed: [Terminal] = []
    /// What he closed in the last minute, by the ticket of its request.
    var closings: [UUID: Closing] = [:]
    /// The close that he can take back.
    var undo: UUID?
    var selection: Terminal.ID? {
        didSet {
            if selection != oldValue {
                opening = nil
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
    private(set) var held: Asker?
    /// Where the tasks that he answers stood, from the answer until the server took it.
    @ObservationIgnored private var askers: [Terminal.ID: Asker] = [:]
    /// The results he opened, by their time. One that he read on the desktop still counts as new.
    var seen: [Terminal.ID: String] = [:] { didSet { if !isSample { defaults.set(seen, forKey: "seen") } } }
    /// The servers whose results the phone keeps count of. What one had finished before is no news, as on the desktop.
    @ObservationIgnored private var met: Set<String> = [] {
        didSet { if !isSample { defaults.set(Array(met), forKey: "met") } }
    }
    /// The task whose result he reads now. It stays under Ready until he leaves it.
    private var reading: Terminal.ID?
    var pins: Set<String> = [] { didSet { if !isSample { defaults.set(Array(pins), forKey: "pins") } } }
    /// The tasks that got their pin because he started them on the go. One that he unpins stays without.
    @ObservationIgnored private var followed: [Terminal.ID] = [] {
        didSet { if !isSample { defaults.set(followed, forKey: "followed") } }
    }
    var snoozes: [String: Date] = [:] {
        didSet {
            putOff = putOff.filter { snoozes[$0.key] != nil }
            if !isSample { defaults.set(snoozes, forKey: "snoozes") }
        }
    }
    /// When the last question came that he snoozed with a task. Only a newer one wakes it.
    private var putOff: [Terminal.ID: Date] = [:] { didSet { if !isSample { defaults.set(putOff, forKey: "putOff") } } }
    // The desktop keeps what needs nothing from him to one line each.
    var folded: Set<Group> = [.running, .watching, .snoozed] {
        didSet { if !isSample { defaults.set(folded.map(\.rawValue), forKey: "foldedGroups") } }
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
            if wide { arrive() }
            full = selection != nil
        }
    }
    /// Whether the terminal on the screen still has the lines of its last size.
    private var resizing = false
    static let changed = "The question changed, so we didn’t send your answer."
    /// The questions he answered here, and whether the agent had long enough to take the answer.
    private var answered: [Asked: Bool] = [:]
    private(set) var api: [UUID: Int] = [:]
    @ObservationIgnored private var reads: [UUID: Read] = [:]
    var expanded: Set<String> = []
    var drafts: [String: String] = [:]
    var attached: [String: Attachments] = [:]
    var query = ""
    var frame: Snapshot?
    var status: [UUID: Status] = [:]
    var servers: [Server] = []
    var isSample = false
    var error: String?
    /// What he sent to a terminal, until the server says that it's there.
    var pending: [Terminal.ID: Request] = [:]
    /// The replies that go out once the bridge knows their terminals.
    @ObservationIgnored private var unsent: Set<Terminal.ID> = []
    /// The terminals that the bridges found on their connections, and whether that's all of them.
    @ObservationIgnored private(set) var known: [UUID: (ids: Set<Terminal.ID>, complete: Bool)] = [:]
    /// Whether the picture is from an earlier connection. The next one can use its numbers again.
    private(set) var stale = false
    /// Whether an agent had the terminal in that picture.
    @ObservationIgnored private var staleAgent = false
    @ObservationIgnored private(set) var lines: [UUID: Line] = [:]
    @ObservationIgnored private var uploads: [UUID: (server: UUID, upload: Upload, done: CheckedContinuation<Bool, Never>)] = [:]
    /// The replies whose photos and voice notes are still on their way.
    @ObservationIgnored private var uploading: Set<UUID> = []
    @ObservationIgnored private var paths: Task<Void, Never>?
    @ObservationIgnored private var resting: Task<Void, Never>?
    @ObservationIgnored private var stay = UIBackgroundTaskIdentifier.invalid
    @ObservationIgnored private var awaiting: Set<UUID> = []
    @ObservationIgnored private let defaults: UserDefaults
    /// What each server said before the app last went away, so that the list is there at the next launch.
    @ObservationIgnored private let store: PrivateFile?
    @ObservationIgnored private var kept: [UUID: Copy]?

    enum Status: String {
        case connecting = "Connecting"
        case online = "Online"
        case reconnecting = "Reconnecting"
        case offline = "Offline"
        case wrongHost = "Host key changed"
        case refused = "Key rejected"

        /// Whether he has to do something, or wait for longer than a moment.
        var isDown: Bool { self == .offline || self == .wrongHost || self == .refused }
    }

    private struct Read {
        let server: UUID
        let request: Request
        let reply: CheckedContinuation<Data?, Never>
    }

    static let unsure = "We don’t know if your reply went through. Check the terminal before sending it again."
    static let unsent = "We couldn’t send your reply because nothing got through for five minutes. "
        + "Everything is still here, so you can tap Send again."
    /// He may have changed his mind after that, or typed it on the desktop.
    private static let patience = Duration.seconds(5 * 60)

    init(defaults: UserDefaults = .standard, directory: URL? = nil) {
        composer = TaskDraft(directory: directory)
        store = directory.map { PrivateFile(url: $0.appending(path: "list.json")) }
        self.defaults = defaults
        self.pins = Set(defaults.stringArray(forKey: "pins") ?? [])
        followed = defaults.stringArray(forKey: "followed") ?? []
        // TODO(revert: 2027-03-01): "folded" is the key of builds before 30 December 2026.
        if let saved = defaults.stringArray(forKey: "foldedGroups") ?? defaults.stringArray(forKey: "folded") {
            folded = Set(saved.compactMap(Group.init))
        }
        fits = !defaults.bool(forKey: "desktopWidth")
        self.snoozes = defaults.dictionary(forKey: "snoozes") as? [String: Date] ?? [:]
        putOff = defaults.dictionary(forKey: "putOff") as? [String: Date] ?? [:]
        seen = defaults.dictionary(forKey: "seen") as? [String: String] ?? [:]
        met = Set(defaults.stringArray(forKey: "met") ?? [])
        if let data = defaults.data(forKey: "servers") {
            servers = (try? JSONDecoder().decode([Server].self, from: data)) ?? []
        }
        updateHosts()
        forgetRemovedHost()
        recall()
    }

    /// Shows the list of the last time until the servers answer. A prewarmed process may first look while the phone is
    /// locked, so the app looks again once it is in front.
    private func recall() {
        guard kept == nil, lines.isEmpty, let store, let copies: [UUID: Copy] = try? store.read() else { return }
        kept = copies
        listed = servers.flatMap { server in
            (copies[server.id]?.tasks ?? []).map { Terminal($0, on: server) }
        }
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
        followed.removeAll { $0.hasPrefix(prefix) }
        snoozes = snoozes.filter { !$0.key.hasPrefix(prefix) }
        seen = seen.filter { !$0.key.hasPrefix(prefix) }
        met.remove(server.id.uuidString)
        drafts = drafts.filter { !$0.key.hasPrefix(prefix) }
        attached = attached.filter { !$0.key.hasPrefix(prefix) }
        expanded = expanded.filter { !$0.hasPrefix(prefix) }
        pending = pending.filter { !$0.key.hasPrefix(prefix) }
        for (ticket, closing) in closings where closing.task.server == server.id { forget(ticket) }
        listed.removeAll { $0.server == server.id }
        lines.removeValue(forKey: server.id)?.stop()
        for (id, entry) in uploads where entry.server == server.id { endUpload(id, done: false) }
        status[server.id] = nil
        defaults.set(try? JSONEncoder().encode(servers), forKey: "servers")
    }

    /// He put the phone away. The connections stay for a moment, because he often comes right back.
    func rest() {
        guard !isSample, resting == nil else { return }
        // Without a line for each server the app hasn't connected yet, and the last list stays.
        if lines.count == servers.count { try? store?.write(lines.mapValues(\.copy)) }
        // The desktop gets the size of the terminal back at once.
        for id in lines.keys { show(nil, on: id) }
        stay = UIApplication.shared.beginBackgroundTask { [weak self] in self?.sleep() }
        resting = Task {
            do { try await Task.sleep(for: .seconds(20)) } catch { return }
            sleep()
        }
    }

    /// iOS is about to stop the app, so the server should not wait for it.
    private func sleep() {
        for (id, line) in lines {
            line.stop()
            lost(id)
        }
        leaveBackground()
    }

    private func leaveBackground() {
        UIApplication.shared.endBackgroundTask(stay)
        stay = .invalid
    }

    /// The picture stays, but it says nothing about what the terminal shows by now.
    private func retire() {
        if !stale { staleAgent = selected?.agent == true }
        stale = true
    }

    private func lost(_ server: UUID) {
        composer.capability(nil, for: server)
        known[server] = nil
        if selected?.server == server { retire() }
        if status[server]?.isDown != true, status[server] != .connecting { status[server] = .reconnecting }
        for (ticket, closing) in closings where closing.task.server == server { closings[ticket]?.waits = true }
        // A bridge without tickets could type them twice.
        for (id, request) in pending where id.hasPrefix(server.uuidString) {
            if request.ticket != nil {
                unsent.insert(id)
                // The picture he saw belongs to this connection.
                pending[id]?.target = nil
            } else {
                pending[id] = nil
                error = "Check the terminal before sending again."
            }
        }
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
        recall()
        connect()
        guard let resting else { return }
        resting.cancel()
        self.resting = nil
        leaveBackground()
        show()
    }

    /// Connects to each server that isn't, and asks the others if they're still there.
    func connect() {
        guard !isSample, !servers.isEmpty else { return }
        let new = servers.filter { lines[$0.id] == nil }
        if !new.isEmpty {
            let key: NIOSSHPrivateKey
            do { key = try Identity.terminals.load() } catch {
                self.error = Identity.message(for: error)
                return
            }
            for server in new {
                let command = Self.command(for: server)
                lines[server.id] = Line(copy: kept?[server.id] ?? Copy()) { copy in
                    // Without tags we can't say what we have, so the bridge starts from nothing.
                    let tags = copy.tags
                    return try await Connection.connect(to: server, identity: key,
                                                        command: [command, tags].joined(separator: " "),
                                                        copy: tags.isEmpty ? Copy() : copy)
                } tell: { [weak self] in self?.hear($0, from: server) }
            }
        }
        for (id, line) in lines {
            if status[id, default: .offline].isDown {
                line.stop()
                status[id] = terminals.contains { $0.server == id } ? .reconnecting : .connecting
            }
            line.wake()
        }
        paths = paths ?? Task { [weak self] in
            var last: [String]?
            for await path in NWPathMonitor() {
                let now = path.status == .satisfied ? path.availableInterfaces.map(\.name) : []
                if last != nil, last != now, !now.isEmpty, self?.resting == nil {
                    self?.lines.values.forEach { $0.wake() }
                }
                last = now
            }
        }
    }

    /// Whether a server may still bring tasks. It says that it's there before it knows them.
    var isConnecting: Bool {
        status.contains { id, status in
            status == .connecting || status == .reconnecting || status == .online && known[id]?.complete == false
        }
    }

    /// The bridge knows from the name which connection this one replaces. Two addresses of the same
    /// server are two connections, so each has its own name.
    private static func command(for server: Server) -> String {
        guard let device = UIDevice.current.identifierForVendor else { return "rex-rune-mobile sync" }
        let hash = SHA256.hash(data: Data((device.uuidString + server.id.uuidString).utf8))
        let name = hash.withUnsafeBytes { UUID(uuid: $0.loadUnaligned(as: uuid_t.self)) }
        return "rex-rune-mobile sync \(name)"
    }

    func hear(_ change: Line.Change, from server: Server) {
        switch change {
        case .opened:
            lost(server.id)
            // An older bridge has to know the tasks before it can show one.
            awaiting.insert(server.id)
            guard current(server.id) else { return }
            if remembers(server.id), resting == nil { show(toShow, on: server.id) }
            for (id, entry) in uploads where entry.server == server.id {
                uploads[id]?.upload.begin().forEach { lines[server.id]?.link?.send($0) }
            }
            for read in reads.values where read.server == server.id { lines[server.id]?.link?.send(read.request) }
        case .batch(let batch):
            for event in batch.events { handle(event, from: server) }
        case .silent: status[server.id] = .reconnecting
        case .back: status[server.id] = .online
        case .lost: lost(server.id)
        case .failed(let count):
            // He sees that it takes longer. We go on trying.
            if count >= 3 { status[server.id] = .offline }
        case .refused(let reason):
            lost(server.id)
            status[server.id] = reason == .wrongHost ? .wrongHost : .refused
        }
    }

    /// Sends the replies that have no answer yet, once the bridge knows their terminals.
    private func sendAgain(on server: UUID) {
        guard let known = known[server] else { return }
        for id in unsent where id.hasPrefix(server.uuidString) {
            guard let request = pending[id], request.ticket.map(uploading.contains) != true else { continue }
            // The bridge finds a terminal before it knows its agent and its question.
            let item = terminals.first { $0.id == id }
            if remembers(server), known.ids.contains(id),
               request.agent == nil || request.agent == item?.agent,
               request.question == nil || request.question == item?.question {
                unsent.remove(id)
                lines[server]?.link?.send(request)
            } else if known.complete {
                unsent.remove(id)
                pending[id] = nil
                error = "Check the terminal before sending again."
            }
        }
    }

    func handle(_ event: Event, from server: Server) {
        func identity(_ block: String) -> String { Terminal.identity(block, on: server) }
        switch event {
        case .file(let id, let bytes):
            reads.removeValue(forKey: id)?.reply.resume(returning: bytes)
        case .inventory(let online, let tasks, let complete, let epoch, let version, let drops):
            defer {
                if toShow?.id != shown { show() }
                noteResult()
            }
            api[server.id] = version
            lines[server.id]?.answers = remembers(server.id)
            let took = dropServer == server && status[server.id] == .online
            if drops, dropServer == nil { dropServer = server }
            if !drops, dropServer == server { dropServer = nil }
            if dropServer == server, !took { Task { await Drops.shared.flush() } }
            let selectedServerChanged = composer.capability(online ? epoch : nil, for: server.id)
            guard online else {
                status[server.id] = .offline
                known[server.id] = nil
                awaiting.insert(server.id)
                if selected?.server == server.id { retire() }
                return
            }
            let previous = selected
            status[server.id] = .online
            if selectedServerChanged { loadProjects() }
            var list = tasks.map { entry in
                var item = Terminal(entry, on: server)
                // An older bridge doesn't tell a result from an idle shell.
                if version < 5, entry.state == .ready, item.result == nil { item.result = entry.since ?? "" }
                return item
            }
            // An agent that a message woke, and that waits again without news, still has its result.
            for index in list.indices where version >= 5 && list[index].state != .ready {
                if let last = listed.first(where: { $0.id == list[index].id }), isUnread(last) {
                    list[index].result = last.result
                    if list[index].since == nil { list[index].since = last.since }
                }
            }
            let ids = Set(list.map(\.id))
            known[server.id] = (ids, complete)
            // After a lost connection the bridge finds the tasks again one by one.
            if !complete {
                list += listed.filter { $0.server == server.id && !ids.contains($0.id) }
            }
            keepClosed(in: &list, from: server.id, listing: ids)
            if starting != nil, server == dropServer,
               list.contains(where: { $0.spoken && !heard.contains($0.id) }) { starting = nil }
            // Each server keeps its place, or the list would change its order with every update.
            let later = servers.drop { $0.id != server.id }.dropFirst().map(\.id)
            listed.removeAll { $0.server == server.id }
            listed.insert(contentsOf: list, at: listed.firstIndex { $0.server.map(later.contains) == true }
                          ?? listed.endIndex)
            wake()
            follow(list)
            if complete, version >= 5, met.insert(server.id.uuidString).inserted {
                for item in list { if let result = item.result, !result.isEmpty { seen[item.id] = result } }
            }
            sendAgain(on: server.id)
            sendClosings(on: server.id)
            if openStartedTask() { return }
            if wide { arrive() }
            guard let previous, previous.server == server.id else { return }
            if selected == nil {
                selection = nil
            } else if ids.contains(previous.id), awaiting.remove(server.id) != nil {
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
            if status[server.id]?.isDown == false && selected?.server == server.id && selected?.block == snapshot.target.id {
                frame = snapshot
                stale = false
                resizing = false
                noteResult()
            }
        case .got(let file, let size):
            for (id, entry) in uploads where entry.server == server.id {
                uploads[id]?.upload.got(file, size).forEach { lines[server.id]?.link?.send($0) }
                if uploads[id]?.upload.isDone == true { endUpload(id, done: true) }
            }
        case .closing(let ticket, let undone, let done): hear(ticket, undone: undone, done: done)
        case .dropped, .pong: break
        case .paused:
            if selected?.server == server.id { retire() }
        case .result(let block, let accepted, let changed, let ticket):
            let id = identity(block)
            guard let request = pending[id], request.ticket == ticket else {
                // A key, which doesn't wait for its answer.
                if !accepted, ticket == nil { error = "Check the terminal before sending again." }
                return
            }
            pending[id] = nil
            unsent.remove(id)
            if !accepted {
                error = changed ? Self.changed
                    : "Check the terminal before sending again."
            } else {
                if let text = request.text, drafts[id] == text { drafts[id] = nil }
                if let files = request.files?.files, attached[id]?.files == files { attached[id] = nil }
                if let question = request.question { finish(question, of: id) }
            }
        }
    }

    /// Pins what he started on the go, once.
    private func follow(_ list: [Terminal]) {
        let new = Set(list.filter(\.phone).map(\.id)).subtracting(followed)
        guard !new.isEmpty else { return }
        pins.formUnion(new)
        // The list also leaves out what a zoom on the desktop hides, so only their number tells when to forget.
        followed = (followed + new).suffix(500)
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
        guard let host = composer.plan.host, let link = lines[host]?.link, let request = composer.read(host) else { return }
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
        guard let server = composer.plan.host, composer.ready else { return }
        guard let files = composer.attached.files, remembers(server) else { return start(on: server, inParts: false) }
        composer.uploading = Task {
            // Without them the task stays a draft, and the next try goes on where this one stopped.
            let there = await upload(files, to: server)
            // On a new connection the projects come after the last part.
            for _ in 0..<400 where there && composer.catalog == nil && !Task.isCancelled { try? await Task.sleep(for: .milliseconds(100)) }
            guard !Task.isCancelled else { return }
            composer.uploading = nil
            if there { start(on: server, inParts: true) }
        }
    }

    /// He closed New Task while his photos were on their way, so nothing starts and everything stays in the draft.
    func keepDraft() {
        composer.uploading?.cancel()
        composer.uploading = nil
    }

    private func start(on server: UUID, inParts: Bool) {
        guard let link = lines[server]?.link,
              let request = composer.start(on: server, inParts: inParts) else { return }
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

    /// Beside the list, shows the first question, unless he already chose a task. The folded phone
    /// stays on the list until he picks one.
    private func arrive() {
        // A question from before the connection may have its answer by now.
        let first = asking.first { item in
            isSample || item.server.flatMap { known[$0] }?.ids.contains(item.id) == true
        }
        if selection == nil, let first { open(first) }
    }

    /// He has read a result once its terminal was on the screen.
    private func noteResult() {
        guard resting == nil else { return }
        let item = toShow
        if reading != nil, reading != item?.id { reading = nil }
        guard let item, !stale, frame?.target.id == item.block ?? item.id,
              let result = item.result, !result.isEmpty, seen[item.id] != result else { return }
        seen[item.id] = result
        reading = item.id
        // The list also leaves out what a zoom on the desktop hides, so only their number tells which to forget.
        if seen.count > 500 {
            seen = Dictionary(uniqueKeysWithValues: seen.sorted { $0.value > $1.value }.prefix(400).map { ($0.key, $0.value) })
        }
    }

    private func isUnread(_ item: Terminal) -> Bool {
        guard let result = item.result else { return false }
        // Without its time we can't tell whether he read this one or an earlier one.
        return result.isEmpty || reading == item.id || seen[item.id] != result
    }

    private func show() {
        defer { noteResult() }
        #if DEBUG && targetEnvironment(simulator)
        if isSample {
            shown = toShow?.id
            frame = selection.flatMap { sampleFrame($0) }
            resizing = false
            return
        }
        #endif
        guard resting == nil else { return }
        let shown = toShow
        // A terminal that only changes its size keeps its lines until the new ones are here.
        if shown?.id != self.shown { frame = nil }
        self.shown = shown?.id
        for id in lines.keys { show(shown, on: id) }
    }

    private func show(_ shown: Terminal?, on server: UUID) {
        var request = Request(op: .show, id: shown?.server == server ? shown?.block : nil)
        if request.id != nil, let grid, fits, current(server) {
            request.cols = grid.cols
            request.rows = grid.rows
        }
        lines[server]?.link?.send(request)
    }

    /// Bridges from before the phone's own width refuse a request with fields they don't know.
    private func current(_ server: UUID) -> Bool { api[server, default: 1] >= 2 }

    /// Whether the bridge knows this phone again, and what it sent before a connection was lost. It
    /// takes files in parts.
    private func remembers(_ server: UUID) -> Bool { api[server, default: 1] >= 4 }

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
        guard let server = item.server, let link = self.lines[server]?.link, let target = frame?.target,
              selected?.id == item.id, target.id == item.block, !stale, status[server] == .online,
              current(server) else { return }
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

    /// Every question, in the order of the list.
    var asking: [Terminal] {
        steps.filter { waits($0) && $0.question != nil }
    }

    /// The tasks with the questions, and beside them those of the same families.
    private var steps: [Terminal] {
        (families(in: .pinned).filter { $0.all.contains(where: asks) } + families(in: .waiting)).flatMap(\.all)
    }

    /// The questions before and after a task, round from the last to the first.
    func questions(around item: Terminal) -> (previous: Terminal, next: Terminal)? {
        let list = steps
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
        guard let server = item.server, let status = status[server], pending[item.id] == nil,
              // Without a connection it waits for the next one.
              status == .online || remembers(server) && [.reconnecting, .offline].contains(status)
        else { return false }
        return question(of: item) != nil
            || (selected?.id == item.id && frame?.target.id == item.block && (!stale || remembers(server)))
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
        if question != nil { askers[item.id] = Asker(item) }
        #if DEBUG && targetEnvironment(simulator)
        if isSample {
            if choice == nil { drafts[item.id] = nil; attached[item.id] = nil }
            if let question { finish(question, of: item.id) }
            return
        }
        #endif
        guard let server = item.server else { return }
        var request = Request(op: question == nil ? .send : .answer, target: question == nil && !stale ? frame?.target : nil,
                              id: question == nil ? nil : item.block, text: text,
                              files: files.map { remembers(server) ? .parts($0) : .whole($0) }, question: question)
        if remembers(server) {
            request.ticket = UUID()
            if question == nil {
                request.id = item.block
                request.agent = stale ? staleAgent : item.agent
            }
        }
        guard let line = request.line else {
            error = "Your reply is too large, so we didn’t send it. Everything is still here. Remove a photo."
            return
        }
        pending[item.id] = request
        guard let ticket = request.ticket else {
            lines[server]?.link?.sendLine(line)
            return
        }
        guard case .parts(let files) = request.files else { return deliver(item.id, ticket: ticket, to: server) }
        // He can be at another terminal by the time they are there.
        pending[item.id]?.target = nil
        uploading.insert(ticket)
        Task {
            let there = await upload(files, to: server)
            uploading.remove(ticket)
            guard pending[item.id]?.ticket == ticket else { return }
            if there { return deliver(item.id, ticket: ticket, to: server) }
            pending[item.id] = nil
            error = Self.unsent
        }
    }

    private func deliver(_ id: Terminal.ID, ticket: UUID, to server: UUID) {
        unsent.insert(id)
        sendAgain(on: server)
        Task {
            try? await Task.sleep(for: Self.patience)
            guard pending[id]?.ticket == ticket else { return }
            pending[id] = nil
            unsent.remove(id)
            error = Self.unsure
        }
    }

    var isUploading: Bool { !uploads.isEmpty }

    /// Whether the server has all of it. It goes on after a lost connection.
    private func upload(_ files: Files, to server: UUID) async -> Bool {
        let id = UUID()
        return await withTaskCancellationHandler {
            await withCheckedContinuation { done in
                var upload = Upload([files.audio].compactMap(\.self) + files.photos)
                upload.begin().forEach { lines[server]?.link?.send($0) }
                uploads[id] = (server, upload, done)
                Task {
                    while let moved = uploads[id]?.upload.moved {
                        if moved.duration(to: .now) >= Self.patience { return endUpload(id, done: false) }
                        try? await Task.sleep(until: moved + Self.patience)
                    }
                }
            }
        } onCancel: {
            Task { @MainActor in endUpload(id, done: false) }
        }
    }

    private func endUpload(_ id: UUID, done: Bool) {
        uploads.removeValue(forKey: id)?.done.resume(returning: done)
    }

    /// He stays on the task and sees how the agent takes his answer.
    private func finish(_ question: Question, of id: Terminal.ID) {
        answered[Asked(id: id, question: question)] = false
        Task {
            try? await Task.sleep(for: .seconds(10))
            // The sample has no agent that takes the answer.
            if !isSample { doubt(question, of: id) }
        }
        let asker = askers.removeValue(forKey: id) ?? terminals.first { $0.id == id }.map(Asker.init)
        if selection == id { held = asker }
    }

    /// The tasks one tap away from an open terminal.
    var switcher: [Terminal] {
        let groups = groups
        let ready = (groups[.ready] ?? []).prefix { isNew($0.root) }
        let near = ((groups[.pinned] ?? []) + (groups[.waiting] ?? []) + ready).flatMap { family in
            [family.root] + family.children.filter(asks)
        }
        return near + terminals.filter { item in item.id == selection && !near.contains { $0.id == item.id } }
    }

    func read(_ path: String, in folder: String?, of item: Terminal) async -> Data? {
        #if DEBUG && targetEnvironment(simulator)
        if isSample { return Self.samplePage }
        #endif
        guard let server = item.server, current(server) else { return nil }
        let id = UUID()
        let request = Request(op: .read, path: path, folder: folder, file: id)
        return await withCheckedContinuation { reply in
            // It goes out again on each new connection.
            reads[id] = Read(server: server, request: request, reply: reply)
            lines[server]?.link?.send(request)
            Task {
                try? await Task.sleep(for: .seconds(30))
                reads.removeValue(forKey: id)?.reply.resume(returning: nil)
            }
        }
    }

    func open(_ address: URL, from item: Terminal) -> OpenURLAction.Result {
        guard address.isFileURL else { return .systemAction }
        file = RemoteFile(item: item, path: address.path(percentEncoded: false))
        return .handled
    }

    func scroll(_ item: Terminal, older: Bool) {
        guard let server = item.server, let link = lines[server]?.link, let target = frame?.target,
              selected?.id == item.id, target.id == item.block, !stale, status[server] == .online else { return }
        link.send(Request(op: .scroll, target: target, older: older))
    }

    /// A key means what he sees now, so it never waits for a connection.
    func takesKeys(_ item: Terminal) -> Bool {
        guard let server = item.server else { return isSample }
        return status[server] == .online && !stale && pending[item.id] == nil
    }

    func send(_ key: TerminalKey, to item: Terminal) {
        guard let server = item.server, let link = lines[server]?.link, let target = frame?.target,
              selected?.id == item.id, target.id == item.block, takesKeys(item) else { return }
        let request = Request(op: .key, target: target, key: key)
        // An older bridge doesn't say which of them it answers.
        if !remembers(server) { pending[item.id] = request }
        link.send(request)
    }

    var selected: Terminal? { terminals.first { $0.id == selection } }

    /// A task with the subtasks that its agent opened. They stay together, as on the desktop.
    struct Family: Identifiable {
        let root: Terminal
        let children: [Terminal]
        var id: Terminal.ID { root.id }
        var all: [Terminal] { [root] + children }
    }

    /// A task that asks something, and since when.
    struct Asker {
        let id: Terminal.ID
        let since: Date?

        init(_ item: Terminal) {
            id = item.id
            since = item.since
        }
    }

    /// Whether it asks him something.
    func waits(_ item: Terminal) -> Bool {
        item.state == .waiting && snoozes[item.id] == nil && (item.question == nil || question(of: item) != nil)
    }

    /// Whether he just answered it and is still there.
    func isAnswered(_ item: Terminal) -> Bool {
        item.id == held?.id && snoozes[item.id] == nil && !waits(item)
    }

    /// Whether its question shows in the list, or that he just answered it.
    func asks(_ item: Terminal) -> Bool { waits(item) || isAnswered(item) }

    /// Since when a family waits for him. An agent that asks again after his answer goes to the
    /// end, but not before he leaves it.
    private func asked(_ family: Family) -> Date {
        family.all.filter(asks).map { item in
            (held?.id == item.id ? held?.since : item.since) ?? .distantPast
        }.min() ?? .distantPast
    }

    /// The same question doesn't wake it, a newer one does.
    func snooze(_ item: Terminal) {
        putOff[item.id] = lastAsked(in: item.id)
        snoozes[item.id] = .now.addingTimeInterval(3600)
    }

    private func wake() {
        let asleep = snoozes.filter { id, _ in (lastAsked(in: id) ?? .distantPast) <= putOff[id] ?? .distantPast }
        if asleep.count < snoozes.count { snoozes = asleep }
    }

    /// When the last question of a task and its subtasks came.
    private func lastAsked(in id: Terminal.ID) -> Date? {
        let lineages = lineages
        return terminals.filter { $0.state == .waiting && lineages[$0.id]?.contains(id) == true }
            .compactMap(\.since).max()
    }

    private func group(for family: Family) -> Group {
        let all = family.all
        if snoozes[family.root.id] != nil { return .snoozed }
        // Under Pinned each task says itself when it waits for him.
        if all.contains(where: { pins.contains($0.id) }) { return .pinned }
        return all.contains(where: asks) ? .waiting : activity(of: family)
    }

    /// Where a family that he doesn't have to answer first belongs without a pin.
    private func activity(of family: Family) -> Group {
        let own = group(of: family.root)
        // It runs as long as a subtask does.
        guard own == .ready, !isNew(family.root) else { return own }
        let runs = family.children.contains { snoozes[$0.id] == nil && group(of: $0) == .running }
        return runs ? .running : own
    }

    /// Where a pinned family would stand without its pin.
    func standing(_ family: Family) -> Group {
        family.all.contains(where: waits) ? .waiting : activity(of: family)
    }

    /// Where a task belongs that he doesn't have to answer first.
    private func group(of item: Terminal) -> Group {
        switch item.state {
        // He answered, and the agent hasn't said yet that it goes on.
        case .waiting: .running
        case .running where !item.watching: .running
        case .running: isUnread(item) ? .ready : .watching
        case .ready where isNew(item): .ready
        case .ready:
            switch item.left {
            case "working": .running
            case "watching": .watching
            default: .ready
            }
        }
    }

    /// Whether it has a result that he hasn't opened yet. An older bridge can't tell one from an empty shell.
    func hasNews(_ item: Terminal) -> Bool { isUnread(item) && reading != item.id && item.result != "" }

    /// Whether a task under Ready has something for him: a result he hasn't read, or paused work.
    private func isNew(_ item: Terminal) -> Bool { item.paused || isUnread(item) }

    private func newest(_ families: [Family]) -> [Family] {
        families.sorted { ($0.root.since ?? .distantPast) > ($1.root.since ?? .distantPast) }
    }

    private func newFirst(_ families: [Family]) -> [Family] {
        families.filter { isNew($0.root) } + families.filter { !isNew($0.root) }
    }

    /// Each task with the one whose agent opened it, and so on up to the root.
    private var lineages: [Terminal.ID: [Terminal.ID]] {
        let parents = Dictionary(terminals.map { ($0.id, $0.parent) }, uniquingKeysWith: { a, _ in a })
        return Dictionary(uniqueKeysWithValues: parents.keys.map { id in
            var line = [id], last = id
            while let parent = parents[last] ?? nil, parents.keys.contains(parent), !line.contains(parent) {
                line.append(parent)
                last = parent
            }
            return (id, line)
        })
    }

    var families: [Family] {
        let lineages = lineages
        let members = Dictionary(grouping: terminals) { lineages[$0.id]?.last ?? $0.id }
        return terminals.compactMap { item in
            guard let family = members[item.id] else { return nil }
            let children = family.filter { $0.id != item.id }
            // What asks comes right below its task.
            return Family(root: item, children: children.filter(asks)
                          + children.filter { !asks($0) })
        }
    }

    /// The oldest question comes first, and under Ready what is new. Under Pinned, Ready follows the questions, then
    /// what still runs.
    private var groups: [Group: [Family]] {
        var groups = Dictionary(grouping: families, by: group)
        groups[.waiting] = groups[.waiting].map(byQuestion)
        groups[.ready] = groups[.ready].map { newFirst(newest($0)) }
        groups[.pinned] = groups[.pinned].map { pinned in
            // What he just answered keeps its place.
            let states = Dictionary(grouping: pinned) { $0.all.contains(where: asks) ? .waiting : activity(of: $0) }
            return byQuestion(states[.waiting] ?? []) + [Group.ready, .running, .watching].flatMap { group in
                let families = newest(states[group] ?? [])
                return group == .ready ? newFirst(families) : families
            }
        }
        return groups
    }

    private func byQuestion(_ families: [Family]) -> [Family] {
        families.sorted { asked($0) < asked($1) }
    }

    func families(in group: Group) -> [Family] { groups[group] ?? [] }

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
