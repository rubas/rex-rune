import Foundation
import Observation

nonisolated enum Harness: String, Codable, CaseIterable {
    case codex, claude, agy

    var title: String {
        switch self {
        case .codex: "Codex"
        case .claude: "Claude"
        case .agy: "Antigravity"
        }
    }
}

nonisolated enum Effort: String, Codable, CaseIterable {
    case low, medium, high, xhigh, max, ultra
    var title: String { self == .xhigh ? "Extra high" : rawValue.capitalized }
}

nonisolated struct Catalog: Decodable, Sendable {
    let projects: [String]
    let agents: [Harness]
    let codexEffort: Bool
    var withoutProject = false
    /// The harnesses whose model can take a voice note.
    var voice: [Harness]?

    var choices: [String] {
        withoutProject ? ["No project"] + projects : projects
    }
}

nonisolated struct Launch: Encodable, Sendable {
    let id: UUID
    let project: String
    let agent: Harness
    let effort: Effort?
    let task: String
    var files: Carried?
}

nonisolated struct LaunchResult: Decodable, Sendable {
    enum Outcome: String, Decodable { case rejected, unknown, opened }
    let start: UUID
    let result: Outcome
    var session, window: String?
    var warning: Bool?
}

struct TaskPlan: Codable, Equatable {
    struct Recent: Codable, Equatable {
        let server: UUID
        let project: String
    }

    var recents: [Recent] = []
    var host: UUID?
    var project: String?
    var harness = Harness.claude
    var effort = Effort.high
    var task = ""
    var unconfirmed = false
}

@Observable
final class TaskDraft {
    struct Host: Identifiable {
        let id: UUID
        let name: String
    }

    enum Listing {
        case loading, ready(Catalog), failed
    }

    var presented = false
    var choosingProject = false
    var hosts: [Host] = []
    var plan = TaskPlan() {
        didSet {
            tooLong = false
            if oldValue.host != plan.host {
                notice = nil
                choosingProject = false
            }
        }
    }
    private var epochs: [UUID: UInt64] = [:]
    var listings: [UUID: Listing] = [:]
    /// Stays in memory, unlike the text.
    var attached = Attachments() { didSet { tooLong = false } }
    var context: Terminal?
    private(set) var notice: String?
    private(set) var savingFailed = false
    private(set) var starting: UUID?
    /// His photos and voice note are on their way, and the task starts once they are there.
    var uploading: Task<Void, Never>?
    var isBusy: Bool { uploading != nil || starting != nil }
    private let file: URL?
    private var saved = TaskPlan()
    private(set) var unreadable = true

    init(directory: URL?) {
        file = directory?.appending(path: "task.json")
        restore()
    }

    // A prewarmed process may first see the draft while the phone is locked.
    func restore() {
        guard unreadable else { return }
        unreadable = false
        guard let file else { return }
        do {
            plan = try JSONDecoder().decode(TaskPlan.self, from: Data(contentsOf: file))
            saved = plan
        } catch CocoaError.fileReadNoSuchFile {
            return
        } catch {
            unreadable = true
        }
    }

    var catalog: Catalog? {
        guard let host = plan.host, case let .ready(catalog) = listings[host] else { return nil }
        return catalog
    }
    var hostName: String { hosts.first { $0.id == plan.host }?.name ?? "Server" }
    var tooLong = false
    var ready: Bool {
        guard let project = plan.project, let catalog, catalog.choices.contains(project),
              catalog.agents.contains(plan.harness), !isBusy, !plan.unconfirmed,
              !tooLong, !unreadable else { return false }
        if attached.voice != nil && !speaks { return false }
        if !attached.isEmpty && !takesFiles || attached.loading > 0 { return false }
        return !attached.isEmpty || !plan.task.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    /// Whether the chosen harness can take a voice note.
    var speaks: Bool { catalog?.voice?.contains(plan.harness) == true }
    /// Bridges from before voice notes take no files.
    var takesFiles: Bool { catalog?.voice != nil }

    func save() {
        guard let file, !unreadable, saved != plan || savingFailed else { return }
        do {
            var directory = file.deletingLastPathComponent()
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try directory.setResourceValues(values)
            try JSONEncoder().encode(plan).write(to: file, options: [.atomic, .completeFileProtection])
            saved = plan
            savingFailed = false
        } catch {
            savingFailed = true
        }
    }

    func forget(_ host: UUID) {
        hosts.removeAll { $0.id == host }
        if context?.server == host { context = nil }
        plan.recents.removeAll { $0.server == host }
        if plan.host == host {
            starting = nil
            plan = TaskPlan(recents: plan.recents)
            attached = Attachments()
        }
        save()
    }

    func compose(from item: Terminal?) {
        guard !isBusy else { return }
        let empty = plan.task.isEmpty && attached.isEmpty && !plan.unconfirmed
        // What he chose counted for the last task only.
        if empty {
            let preset = TaskPlan()
            (plan.harness, plan.effort) = (preset.harness, preset.effort)
        }
        if empty, let item, let server = item.server {
            plan.host = server
            plan.project = item.repository
            context = item.repository == nil ? item : nil
            resolveContext()
        } else if plan.host == nil && hosts.count == 1 {
            plan.host = hosts[0].id
        }
        choosingProject = false
        presented = true
    }

    private func resolveContext() {
        guard let context, let catalog, plan.host == context.server else { return }
        let matches = catalog.choices.filter { String($0.split(separator: "/").last ?? "") == context.project }
        // Repositories with the same basename require an explicit choice.
        plan.project = matches.count == 1 ? matches.first : nil
        self.context = nil
    }

    @discardableResult
    func capability(_ epoch: UInt64?, for server: UUID) -> Bool {
        guard epochs[server] != epoch else { return false }
        epochs[server] = epoch
        listings[server] = nil
        guard server == plan.host else { return false }
        starting = nil
        notice = nil
        return true
    }

    func disconnect() {
        for host in epochs.keys { capability(nil, for: host) }
    }

    func read(_ server: UUID) -> Request? {
        guard presented, plan.host == server, let epoch = epochs[server],
              starting == nil, listings[server] == nil else { return nil }
        notice = nil
        listings[server] = .loading
        return Request(op: .projects, epoch: epoch)
    }

    func receive(_ catalog: Catalog?, epoch: UInt64, server: UUID) {
        guard epochs[server] == epoch, case .loading = listings[server] else { return }
        listings[server] = catalog.map(Listing.ready) ?? .failed
        resolveContext()
    }

    func start(on server: UUID, inParts: Bool = false) -> (launch: Launch, line: Data)? {
        guard ready, server == plan.host, let epoch = epochs[server], let catalog,
              let project = plan.project else { return nil }
        let effort = plan.harness == .codex && catalog.codexEffort ? plan.effort : nil
        let launch = Launch(id: UUID(), project: project, agent: plan.harness, effort: effort, task: plan.task,
                            files: attached.files.map { inParts ? .parts($0) : .whole($0) })
        let request = Request(op: .start, epoch: epoch, launch: launch)
        guard let line = request.line else {
            tooLong = true
            save()
            return nil
        }
        // Persist uncertainty before any bytes leave the phone. A relaunch can
        // never turn a lost acknowledgement into an ordinary unsent draft.
        plan.unconfirmed = true
        save()
        if savingFailed {
            plan.unconfirmed = false
            return nil
        }
        starting = launch.id
        listings[server] = nil
        return (launch, line)
    }

    func finish(_ response: LaunchResult, from server: UUID) -> Bool {
        guard response.start == starting, server == plan.host else { return false }
        starting = nil
        switch response.result {
        case .unknown:
            return false
        case .rejected:
            plan.unconfirmed = false
            notice = "The server couldn’t start this task. Check the project and harness."
            save()
            return false
        case .opened:
            guard let project = plan.project, let session = response.session, !session.isEmpty,
                  let window = response.window, !window.isEmpty else { return false }
            let recent = TaskPlan.Recent(server: server, project: project)
            plan.recents = Array(([recent] + plan.recents.filter { $0 != recent }).prefix(10))
            plan.unconfirmed = false
            plan.task = ""
            attached = Attachments()
            presented = false
            save()
            return true
        }
    }
}
