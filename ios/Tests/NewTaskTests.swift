import Foundation
import Testing
@testable import RexRune

@Suite @MainActor
struct NewTaskTests {
    private let host = UUID()
    private let catalog = Catalog(projects: ["team/Maps", "demo/Maps", "team/Studio"],
                                  agents: [.codex, .agy, .claude], codexEffort: true)

    private func composer(directory: URL? = nil) -> TaskDraft {
        let draft = TaskDraft(directory: directory)
        draft.hosts = [.init(id: host, name: "server")]
        draft.compose(from: nil)
        draft.capability(7, for: host)
        #expect(draft.read(host)?.epoch == 7)
        draft.receive(catalog, epoch: 7, server: host)
        draft.plan.project = "team/Studio"
        draft.plan.task = "Keep this draft"
        draft.plan.effort = .xhigh
        return draft
    }

    @Test func projectContextAndRestoredDraft() {
        let draft = composer()
        let other = UUID()
        var item = Terminal(id: "a", server: other, host: "build", project: "Maps", title: "Maps",
                            topic: "", state: .ready, parent: nil)
        let original = draft.plan
        draft.compose(from: item)
        #expect(draft.plan == original)
        draft.plan.task = ""
        draft.listings[other] = .ready(catalog)
        draft.compose(from: item)
        #expect(draft.plan.host == other)
        #expect(draft.plan.project == nil)
        item.repository = "demo/Maps"
        draft.compose(from: item)
        #expect(draft.plan.project == "demo/Maps")
    }

    private func rejectedDraft() throws -> TaskDraft {
        let draft = composer()
        let request = try #require(draft.start(on: host))
        _ = draft.finish(.init(start: request.launch.id, result: .rejected), from: host)
        #expect(draft.notice != nil)
        return draft
    }

    @Test func rejectionEndsWhenTheSameServerReloadsOrDisconnects() throws {
        let draft = try rejectedDraft()
        draft.presented = false
        draft.compose(from: nil)
        #expect(draft.read(host)?.epoch == 7)
        #expect(draft.notice == nil)
        draft.receive(catalog, epoch: 7, server: host)
        #expect(draft.ready)
        #expect(draft.plan.task == "Keep this draft")

        let offline = try rejectedDraft()
        offline.disconnect()
        #expect(offline.notice == nil)
        #expect(!offline.ready)
        #expect(offline.plan.task == draft.plan.task)
    }

    @Test func anotherServerConnectingDoesNotReloadARejectedTask() throws {
        let draft = try rejectedDraft()
        let other = UUID()
        let reload = draft.capability(2, for: other)
        #expect(!reload)
        if reload { _ = draft.read(host) }
        #expect(draft.notice != nil)

        draft.plan.host = other
        #expect(draft.read(other)?.epoch == 2)
        draft.receive(catalog, epoch: 2, server: other)
        #expect(draft.catalog?.projects == catalog.projects)
    }

    @Test func changingServersClearsStartErrorsWhileClosed() throws {
        let draft = try rejectedDraft()
        draft.plan.task = ""
        draft.presented = false
        let other = UUID()
        let item = Terminal(id: "a", server: other, host: "build", project: "Maps", title: "Maps",
                            topic: "", state: .ready, parent: nil)
        draft.compose(from: item)
        #expect(draft.plan.host == other)
        #expect(draft.notice == nil)
    }

    @Test func oldBridgeAndChangedEpoch() throws {
        let draft = TaskDraft(directory: nil)
        draft.hosts = [.init(id: host, name: "studio")]
        draft.compose(from: nil)
        let old = Data(#"{"online":true,"complete":true,"tasks":[]}"#.utf8)
        guard case let .inventory(_, _, _, epoch, api, drops) = try JSONDecoder().decode(Event.self, from: old) else {
            Issue.record("Missing inventory")
            return
        }
        #expect(api == 1 && !drops)
        draft.capability(epoch, for: host)
        #expect(draft.read(host) == nil)
        draft.capability(1, for: host)
        #expect(draft.read(host)?.epoch == 1)
        draft.capability(2, for: host)
        #expect(draft.read(host)?.epoch == 2)
        draft.receive(catalog, epoch: 1, server: host)
        #expect(draft.catalog == nil)
        draft.receive(catalog, epoch: 2, server: host)
        #expect(draft.catalog != nil)
    }

    @Test(arguments: Harness.allCases)
    func effortOnlyForCodex(_ agent: Harness) throws {
        let draft = composer()
        draft.plan.harness = agent
        let request = try #require(draft.start(on: host))
        #expect(request.launch.agent == agent)
        #expect(request.launch.effort == (agent == .codex ? .xhigh : nil))
        #expect(draft.start(on: host) == nil)
    }

    @Test func aHarnessCountsForOneTask() throws {
        let draft = composer()
        #expect(draft.plan.harness == .claude)
        draft.plan.harness = .codex
        draft.compose(from: nil)
        #expect(draft.plan.harness == .codex, "the unsent task keeps it")
        let launch = try #require(draft.start(on: host)?.launch)
        #expect(draft.finish(.init(start: launch.id, result: .opened, session: "s", window: "w"), from: host))
        draft.compose(from: nil)
        #expect(draft.plan.harness == .claude)
        #expect(draft.plan.effort == .high)
    }

    @Test func aVoiceNoteIsATaskWhereTheHarnessTakesIt() throws {
        let draft = composer()
        draft.plan.harness = .codex
        draft.plan.task = ""
        #expect(!draft.ready)
        draft.attached.voice = .init(audio: Data([1]), length: 2)
        #expect(!draft.ready, "an older bridge takes none")
        var catalog = catalog
        catalog.voice = [.codex]
        draft.listings[host] = .ready(catalog)
        #expect(draft.ready)
        draft.plan.harness = .claude
        #expect(!draft.ready)
        draft.plan.harness = .codex
        let launch = try #require(draft.start(on: host)?.launch)
        #expect(launch.files?.files.audio == Data([1]))
        _ = draft.finish(.init(start: launch.id, result: .rejected), from: host)
        #expect(!draft.attached.isEmpty, "he can try again")
        draft.listings[host] = .ready(catalog)
        let again = try #require(draft.start(on: host)?.launch)
        #expect(draft.finish(.init(start: again.id, result: .opened, session: "s", window: "w"), from: host))
        #expect(draft.attached.isEmpty)
    }

    @Test func protectionAndRelaunch() throws {
        let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let draft = composer(directory: directory)
        draft.save()
        #expect(try directory.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true)
        #expect(TaskDraft(directory: directory).plan == draft.plan)

        let launch = try #require(draft.start(on: host)?.launch)
        let restored = TaskDraft(directory: directory)
        #expect(restored.plan.unconfirmed)
        #expect(restored.plan == draft.plan)
        let success = LaunchResult(start: launch.id, result: .opened, session: "s", window: "w")
        #expect(!draft.finish(success, from: UUID()))
        #expect(draft.finish(success, from: host))
        let after = TaskDraft(directory: directory)
        #expect(after.plan.task.isEmpty)
        #expect(!after.plan.unconfirmed)
        #expect(after.plan.recents.first?.project == "team/Studio")
        after.forget(host)
        #expect(TaskDraft(directory: directory).plan == TaskPlan())
    }

    @Test func deliveryOrder() throws {
        // The app can go to the background, receive a reply or be tapped
        // again in any order. Only the current connection can confirm a start.
        for order in [[0,1,2], [0,2,1], [1,0,2], [1,2,0], [2,0,1], [2,1,0]] {
            let draft = composer()
            let launch = try #require(draft.start(on: host)?.launch)
            for event in order {
                switch event {
                case 0: draft.capability(nil, for: host)
                case 1:
                    _ = draft.finish(.init(start: launch.id, result: .opened, session: "s", window: "w"), from: host)
                default: #expect(draft.start(on: host) == nil)
                }
            }
            let lost = order.firstIndex(of: 0)! < order.firstIndex(of: 1)!
            #expect(draft.plan.unconfirmed == lost)
            #expect(draft.plan.task == (lost ? launch.task : ""))
        }
    }

    @Test func launchWireLimitIncludesJSONEscaping() throws {
        let draft = composer()
        let original = String(repeating: "\n", count: 66_000)
        draft.plan.task = original + "end"
        #expect(draft.start(on: host) == nil)
        #expect(draft.tooLong)
        #expect(draft.plan.task == original + "end")
        #expect(!draft.plan.unconfirmed)
        draft.presented = false
        draft.forget(host)
        draft.compose(from: nil)
        #expect(!draft.tooLong)
        #expect(draft.hosts.isEmpty)

        let larger = composer()
        larger.plan.task = String(repeating: "x", count: 120_000)
        let line = try #require(larger.start(on: host)?.line)
        #expect(line.last == 10)
        #expect(line.count <= 128 * 1024)
    }

    private func startingTask() throws -> (Workspace, Server, Launch) {
        let server = Server(id: host, address: "localhost", port: 22, username: "test", hostKey: "")
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        workspace.isSample = true
        let draft = workspace.composer
        draft.plan = TaskPlan(host: host, project: "team/Studio", task: "Start here")
        draft.capability(1, for: host)
        draft.listings[host] = .ready(catalog)
        let launch = try #require(draft.start(on: host)?.launch)
        return (workspace, server, launch)
    }

    @Test(arguments: [true, false])
    func lateInventoryPreservesWorktreeWarning(warning: Bool) throws {
        let (workspace, server, launch) = try startingTask()
        workspace.handle(.started(.init(start: launch.id, result: .opened, session: "s",
                                        window: "new", warning: warning)), from: server)
        workspace.openingTimedOut(launch.id)
        #expect(workspace.error?.contains(warning ? "worktree" : "Tasks") == true)
    }

    @Test(arguments: [true, false])
    func openOnlyTheAcknowledgedWindow(inventoryFirst: Bool) throws {
        let (workspace, server, launch) = try startingTask()
        let reply = Event.started(.init(start: launch.id, result: .opened, session: "s", window: "new"))
        let wrong = Entry(id: "wrong", project: "Studio", title: "A", topic: "", state: .ready,
                          parent: nil, session: "s", window: "other")
        let right = Entry(id: "right", project: "Studio", title: "B", topic: "", state: .ready,
                          parent: nil, session: "s", window: "new")
        let list = Event.inventory(online: true, tasks: [wrong, right], projects: 1)
        for event in inventoryFirst ? [list, reply] : [reply, list] {
            workspace.handle(event, from: server)
        }
        #expect(workspace.selected?.block == "right")
    }

    @Test func lostReplyCannotTargetAnotherServer() throws {
        let draft = composer()
        let first = try #require(draft.start(on: host)?.launch)
        #expect(!draft.finish(.init(start: first.id, result: .unknown), from: host))
        draft.listings[host] = .ready(catalog)
        #expect(draft.start(on: host) == nil)
        #expect(draft.plan.task == first.task)
        draft.plan.unconfirmed = false
        let second = try #require(draft.start(on: host)?.launch)
        #expect(!draft.finish(.init(start: first.id, result: .opened, session: "s", window: "w"), from: host))
        #expect(draft.starting == second.id)
        draft.forget(host)
        #expect(!draft.finish(.init(start: second.id, result: .opened, session: "s", window: "w"), from: host))
        #expect(draft.plan.task.isEmpty)
    }

    @Test func protectedDraftBecomesReadable() throws {
        let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let file = directory.appending(path: "task.json")
        try Data().write(to: file)
        let draft = TaskDraft(directory: directory)
        #expect(draft.unreadable)
        draft.save()
        #expect(try Data(contentsOf: file).isEmpty)
        let plan = TaskPlan(host: host, project: "team/Studio", task: "Before locking")
        try JSONEncoder().encode(plan).write(to: file)
        draft.restore()
        #expect(!draft.unreadable)
        #expect(draft.plan == plan)
    }
}
