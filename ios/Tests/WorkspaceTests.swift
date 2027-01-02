import Testing
import UIKit
import Foundation
@testable import RexRune

@Suite @MainActor
struct WorkspaceTests {
    private func makeWorkspace() -> Workspace {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        workspace.isSample = true
        return workspace
    }

    private func server() -> Server {
        Server(id: UUID(), address: "localhost", port: 22, username: "test", hostKey: "")
    }

    @Test func voiceAndKeyRequests() throws {
        let target = Target(id: "block", host: 3, stream: 2)
        let audio = Data(repeating: 0xff, count: 240_610)
        let line = try #require(Request(op: .send, target: target, files: .whole(Files(audio: audio))).line)
        let object = try #require(JSONSerialization.jsonObject(with: line) as? [String: Any])
        let files = try #require(object["files"] as? [String: Any])
        #expect(files["audio"] as? String == audio.base64EncodedString())
        #expect(object.keys.sorted() == ["files", "op", "target"], "an older bridge refuses what it doesn't know")
        #expect(line.last == 10)
        #expect(TerminalKey.allCases.prefix(5).map(\.rawValue) == ["arrow_left", "arrow_up", "arrow_down", "arrow_right", "enter"])
    }

    @Test func pinAndSnooze() {
        let workspace = makeWorkspace()
        let host = server()
        let parent = Entry(id: "parent", project: "Project", title: "Parent", topic: "", state: .running, parent: nil)
        let child = Entry(id: "child", project: "Project", title: "Child", topic: "", state: .ready, parent: "parent")
        let waiting = Entry(id: "waiting", project: "Project", title: "Question", topic: "", state: .waiting, parent: "parent")
        workspace.handle(.inventory(online: true, tasks: [parent, child, waiting]), from: host)
        let item = workspace.terminals[0]
        workspace.pins.insert(item.id)
        // What waits comes right below its task, which says so itself.
        let family = workspace.families(in: .pinned)
        #expect(family.map(\.root) == [item])
        #expect(family.first?.children == [workspace.terminals[2], workspace.terminals[1]])
        #expect(family.map(workspace.standing) == [.waiting])
        #expect(workspace.families(in: .waiting).isEmpty)
        workspace.snoozes[item.id] = .distantFuture
        #expect(workspace.families(in: .snoozed).map(\.root) == [item])
        #expect(workspace.families(in: .pinned).isEmpty)
    }

    @Test func pinnedTasksComeInTheOrderHeNeedsThem() {
        let workspace = makeWorkspace()
        let host = server()
        var watches = task("watches", .running)
        watches.watching = true
        let tasks = [task("runs", .running), watches, task("done"), task("parent"),
                     task("child", .running, parent: "parent"), task("new", result: "1"), asking("asks")]
        workspace.handle(.inventory(online: true, tasks: [], api: 5), from: host)
        workspace.handle(.inventory(online: true, tasks: tasks, api: 5), from: host)
        for item in workspace.terminals { workspace.pins.insert(item.id) }
        let pinned = workspace.families(in: .pinned)
        #expect(pinned.map(\.root.title) == ["asks", "new", "done", "runs", "parent", "watches"])
        #expect(pinned.map(workspace.standing) == [.waiting, .ready, .ready, .running, .running, .watching])
        #expect(workspace.asking.map(\.title) == ["asks"])
        #expect(workspace.switcher.map(\.title) == ["asks", "new", "done", "runs", "parent", "watches"])
    }

    @Test func whatHeStartedOnTheGoGetsOnePin() {
        let defaults = UserDefaults(suiteName: UUID().uuidString)!
        let host = server()
        var mine = task("mine", .running)
        mine.phone = true
        let tasks = [mine, task("other", .running)]
        var workspace = Workspace(defaults: defaults)
        workspace.handle(.inventory(online: true, tasks: tasks), from: host)
        #expect(workspace.families(in: .pinned).map(\.root.title) == ["mine"])
        workspace.pins = []
        workspace.handle(.inventory(online: true, tasks: tasks), from: host)
        #expect(workspace.pins.isEmpty, "he took it away")
        workspace = Workspace(defaults: defaults)
        workspace.handle(.inventory(online: true, tasks: tasks), from: host)
        #expect(workspace.pins.isEmpty, "also after the app starts again")
    }

    @Test func anAnswerKeepsItsPlaceUnderPinned() {
        let workspace = makeWorkspace()
        let host = server()
        workspace.handle(.inventory(online: true, tasks: [task("new", result: "1"), asking("a"), asking("b")], api: 5), from: host)
        for item in workspace.terminals { workspace.pins.insert(item.id) }
        let id = workspace.terminals[1].id
        workspace.selection = id
        workspace.pending[id] = Request(op: .answer, id: "a", text: "1. Yes", question: workspace.terminals[1].question)
        workspace.handle(.result(id: "a", accepted: true), from: host)
        #expect(workspace.families(in: .pinned).map(\.root.title).prefix(2) == ["a", "b"])
        #expect(workspace.families(in: .pinned).first.map(workspace.standing) == .running)
        workspace.selection = nil
        #expect(workspace.families(in: .pinned).first?.root.title == "b")
    }

    private func asking(_ id: String, stamp: String = "1") -> Entry {
        Entry(id: id, project: "P", title: id, topic: "", state: .waiting, parent: nil,
              question: Question(record: "ask", text: "Ship it?", stamp: stamp, choices: ["Yes", "No"]))
    }

    @Test func anAnswerStaysOnItsTask() throws {
        let workspace = makeWorkspace()
        let host = server()
        workspace.handle(.inventory(online: true, tasks: ["a", "b", "c"].map { asking($0) }), from: host)
        let ids = workspace.asking.map(\.id)
        #expect(ids.count == 3)
        workspace.selection = ids[1]
        workspace.pending[ids[1]] = Request(op: .answer, id: "b", text: "1. Yes",
                                             question: workspace.terminals[1].question)
        workspace.handle(.result(id: "b", accepted: true), from: host)
        #expect(workspace.selection == ids[1])
        #expect(workspace.asking.map(\.id) == [ids[0], ids[2]])
        #expect(workspace.families(in: .waiting).map(\.root.id) == ids, "it keeps its place while he looks at it")
        let answered = workspace.terminals[1]
        #expect(workspace.questions(around: answered)?.previous.id == ids[0])
        #expect(workspace.questions(around: answered)?.next.id == ids[2])
        #expect(workspace.questions(around: workspace.terminals[2])?.next.id == ids[0], "round to the first")
        workspace.snoozes[ids[1]] = .distantFuture
        #expect(workspace.families(in: .snoozed).map(\.root.id) == [ids[1]])
        #expect(workspace.questions(around: answered)?.next.id == ids[0], "the way on stays after a snooze")
        workspace.snoozes = [:]
        workspace.selection = ids[2]
        #expect(workspace.families(in: .running).map(\.root.id) == [ids[1]], "until the agent says that it goes on")
        workspace.doubt(try #require(workspace.terminals[1].question), of: ids[1])
        var still = asking("b")
        for works in [true, false] {
            still.works = works
            workspace.handle(.inventory(online: true, tasks: [asking("a"), still, asking("c")]), from: host)
            #expect(workspace.asking.contains { $0.id == ids[1] } != works, "it asks on and doesn't work")
        }
        workspace.snoozes[ids[1]] = .distantFuture
        #expect(!workspace.asking.contains { $0.id == ids[1] })
        workspace.snoozes = [:]
        // The same words asked again are a new question.
        workspace.handle(.inventory(online: true, tasks: [asking("a"), asking("b", stamp: "2"), asking("c")]), from: host)
        #expect(workspace.asking.map(\.id) == ids)
    }

    @Test func theFirstQuestionOpensOnlyBesideTheList() {
        let host = server()
        for wide in [false, true] {
            let workspace = makeWorkspace()
            workspace.wide = wide
            workspace.handle(.inventory(online: true, tasks: [], complete: false), from: host)
            workspace.handle(.inventory(online: true, tasks: [asking("a")]), from: host)
            #expect((workspace.selection != nil) == wide, "the folded phone stays on the list")
            #expect(workspace.full == wide)
        }
    }

    private func task(_ id: String, _ state: Terminal.State = .ready, result: String? = nil,
                      parent: String? = nil) -> Entry {
        var entry = Entry(id: id, project: "P", title: id, topic: "", state: state, parent: parent)
        entry.result = result
        return entry
    }

    /// Opens a task and gets its terminal.
    private func read(_ item: Terminal, in workspace: Workspace, from host: Server) {
        workspace.open(item)
        workspace.handle(.frame(Snapshot(target: Target(id: item.block!, host: 1, stream: 1), rows: [], bg: 0)), from: host)
    }

    @Test func aQuestionBesideWorkNeedsHim() throws {
        let workspace = makeWorkspace()
        let host = server()
        workspace.wide = true
        // Its subagents work on. The bridge says so for an older app, which kept such a question under Running.
        func busy(_ id: String, parent: String = "null") throws -> Entry {
            try JSONDecoder().decode(Entry.self, from: Data("""
                {"id": "\(id)", "project": "P", "title": "\(id)", "topic": "", "state": "waiting", "parent": \(parent),
                 "works": true, "beside": true, "question": {"record": "ask", "text": "Ship it?", "choices": ["Yes", "No"]}}
                """.utf8))
        }
        workspace.handle(.inventory(online: true, tasks: [try busy("a")], complete: false, api: 5), from: host)
        #expect(workspace.selected?.title == "a")
        let tasks = [task("b", .running), try busy("c", parent: "\"b\""), task("d", .running), try busy("a")]
        workspace.handle(.inventory(online: true, tasks: tasks, api: 5), from: host)
        #expect(workspace.families(in: .waiting).map(\.root.title) == ["b", "a"], "a subtask brings its task along")
        #expect(workspace.families(in: .running).map(\.root.title) == ["d"])
        #expect(workspace.asking.map(\.title) == ["c", "a"])
    }

    @Test func theOldestQuestionComesFirst() {
        let workspace = makeWorkspace()
        let host = server()
        func since(_ minute: Int, _ entry: Entry) -> Entry {
            var entry = entry
            entry.since = "2026-12-30T10:\(minute):00+04:00"
            return entry
        }
        func waiting() -> [String] { workspace.families(in: .waiting).map(\.root.title) }
        workspace.handle(.inventory(online: true, tasks: [since(30, asking("a")), since(10, asking("b")),
                                                          since(20, asking("c"))], api: 5), from: host)
        #expect(waiting() == ["b", "c", "a"])
        workspace.selection = workspace.terminals[1].id
        workspace.reply(to: workspace.terminals[1], with: "1. Yes")
        workspace.handle(.inventory(online: true, tasks: [since(30, asking("a")), since(40, task("b", .running)),
                                                          since(20, asking("c"))], api: 5), from: host)
        #expect(waiting() == ["b", "c", "a"], "it keeps its place while he is there")
        workspace.handle(.inventory(online: true, tasks: [since(30, asking("a")), since(41, asking("b", stamp: "2")),
                                                          since(20, asking("c"))], api: 5), from: host)
        #expect(waiting() == ["b", "c", "a"])
        workspace.selection = nil
        #expect(waiting() == ["c", "a", "b"], "it asked again after his answer")
    }

    @Test func aResultIsReadOnceHeOpenedIt() {
        let defaults = UserDefaults(suiteName: UUID().uuidString)!
        let host = server()
        let workspace = Workspace(defaults: defaults)
        func titles(_ group: Group, _ workspace: Workspace) -> [String] {
            workspace.families(in: group).map(\.root.title)
        }
        var paused = task("paused")
        paused.paused = true
        let shell = task("shell")
        var left = task("left", result: "1")
        left.left = "watching"
        workspace.handle(.inventory(online: true, tasks: [task("a", result: "0")], api: 5), from: host)
        #expect(titles(.ready, workspace) == ["a"])
        #expect(workspace.switcher.isEmpty, "what was there before is no news")
        workspace.handle(.inventory(online: true, tasks: [task("a", result: "1"), shell, paused, left], api: 5), from: host)
        #expect(titles(.ready, workspace) == ["a", "paused", "left", "shell"], "what is new comes first")
        #expect(workspace.switcher.map(\.title) == ["a", "paused", "left"])
        #expect(workspace.terminals.filter(workspace.hasNews).map(\.title) == ["a", "left"])
        workspace.open(workspace.terminals[0])
        workspace.full = false
        #expect(titles(.ready, workspace) == ["a", "paused", "left", "shell"], "its terminal never came")
        read(workspace.terminals[0], in: workspace, from: host)
        #expect(titles(.ready, workspace) == ["a", "paused", "left", "shell"], "it stays while he reads it")
        read(workspace.terminals[3], in: workspace, from: host)
        workspace.full = false
        #expect(titles(.ready, workspace) == ["paused", "a", "shell"])
        #expect(titles(.watching, workspace) == ["left"], "what goes on there decides")
        workspace.open(workspace.terminals[0])
        #expect(titles(.ready, workspace) == ["paused", "a", "shell"], "an old result is no news again")

        let next = Workspace(defaults: defaults)
        func new() -> [String] { next.switcher.map(\.title) }
        next.handle(.inventory(online: true, tasks: [task("a", result: "1")], complete: false, api: 5), from: host)
        #expect(titles(.ready, next) == ["a"] && new().isEmpty)
        next.handle(.inventory(online: true, tasks: [task("a", result: "2")], api: 5), from: host)
        #expect(new() == ["a"], "a newer result")
        next.handle(.inventory(online: true, tasks: [], api: 5), from: host)
        next.handle(.inventory(online: true, tasks: [task("left", result: "1")], api: 5), from: host)
        #expect(titles(.ready, next) == ["left"] && new().isEmpty, "a zoom on the desktop hid it for a while")
    }

    @Test func aTurnWithoutNewsKeepsAnUnreadResult() {
        let workspace = makeWorkspace()
        let host = server()
        var left = task("a", result: "1")
        left.left = "watching"
        left.since = "2026-12-30T10:00:00Z"
        var watches = task("a", .running)
        watches.watching = true
        workspace.handle(.inventory(online: true, tasks: [], api: 5), from: host)
        workspace.handle(.inventory(online: true, tasks: [left], api: 5), from: host)
        workspace.handle(.inventory(online: true, tasks: [task("a", .running)], api: 5), from: host)
        #expect(workspace.families(in: .running).count == 1)
        workspace.handle(.inventory(online: true, tasks: [task("a", .waiting)], api: 5), from: host)
        workspace.handle(.inventory(online: true, tasks: [watches], api: 5), from: host)
        #expect(workspace.families(in: .ready).count == 1)
        #expect(workspace.terminals[0].since != nil, "or it would come last under Pinned")
        read(workspace.terminals[0], in: workspace, from: host)
        workspace.full = false
        workspace.handle(.inventory(online: true, tasks: [watches], api: 5), from: host)
        #expect(workspace.families(in: .watching).count == 1)
    }

    @Test func anOlderBridgeKeepsWhatItCantTellUnderReady() {
        let workspace = makeWorkspace()
        let host = server()
        var timed = task("timed")
        timed.since = "2026-12-30T10:00:00Z"
        workspace.handle(.inventory(online: true, tasks: [timed, task("untimed")], api: 4), from: host)
        for item in workspace.terminals { read(item, in: workspace, from: host) }
        workspace.selection = nil
        #expect(workspace.families(in: .ready).map(\.root.title) == ["untimed", "timed"])
        #expect(workspace.switcher.map(\.title) == ["untimed"])
        #expect(!workspace.terminals.contains(where: workspace.hasNews), "it could be an empty shell")
    }

    @Test func aFamilyRunsAsLongAsASubtaskDoes() {
        let workspace = makeWorkspace()
        let host = server()
        workspace.handle(.inventory(online: true, tasks: [task("a"), task("b", .running, parent: "a")], api: 5), from: host)
        #expect(workspace.families(in: .running).map(\.root.title) == ["a"])
        workspace.handle(.inventory(online: true, tasks: [task("a"), task("b", result: "1", parent: "a")], api: 5), from: host)
        #expect(workspace.families(in: .ready).map(\.root.title) == ["a"])
    }

    @Test func onlyANewerQuestionWakesASnoozedTask() {
        let workspace = makeWorkspace()
        let host = server()
        func tell(_ minute: Int?) {
            var child = minute == nil ? task("b", .running) : asking("b", stamp: "\(minute!)")
            child.since = "2026-12-30T10:\(minute ?? 59):00Z"
            let parent = Entry(id: "a", project: "P", title: "a", topic: "", state: .running, parent: nil)
            let nested = Entry(id: "b", project: "P", title: "b", topic: "", state: child.state, parent: "a",
                               question: child.question, since: child.since)
            workspace.handle(.inventory(online: true, tasks: [parent, nested], api: 5), from: host)
        }
        tell(10)
        workspace.snooze(workspace.terminals[0])
        #expect(workspace.families(in: .snoozed).count == 1)
        #expect(workspace.asking.isEmpty)
        tell(10)
        tell(nil)
        #expect(workspace.families(in: .snoozed).count == 1, "neither the same question nor work")
        tell(20)
        #expect(workspace.snoozes.isEmpty)
        #expect(workspace.families(in: .waiting).count == 1)
    }

    @Test func whatHeFoldedStays() {
        let defaults = UserDefaults(suiteName: UUID().uuidString)!
        defaults.set(["Running"], forKey: "folded")
        let workspace = Workspace(defaults: defaults)
        #expect(workspace.folded == [.running], "from an older build")
        workspace.folded.toggle(.watching)
        #expect(Workspace(defaults: defaults).folded == [.running, .watching])
        defaults.set(["Running", "Idle"], forKey: "foldedGroups")
        #expect(Workspace(defaults: defaults).folded == [.running], "a group that is gone")
    }

    @Test func aVoiceNoteHoldsItsPlaceUntilItsTaskIsHere() {
        let workspace = makeWorkspace()
        let host = server()
        func spoken(_ id: String) -> Entry {
            var entry = Entry(id: id, project: "P", title: id, topic: "", state: .running, parent: nil)
            entry.spoken = true
            return entry
        }
        workspace.servers = [host]
        workspace.handle(.inventory(online: true, tasks: [spoken("old")], drops: true), from: host)
        workspace.tookNote()
        // A new task is in the list before its agent says that he started it by voice.
        workspace.handle(.inventory(online: true, tasks: [asking("new")], drops: true), from: host)
        workspace.handle(.inventory(online: true, tasks: [spoken("old"), asking("new")], drops: true), from: host)
        #expect(workspace.starting != nil, "neither an earlier note nor another task is his new one")
        workspace.handle(.inventory(online: true, tasks: [spoken("old"), spoken("new")], drops: true), from: host)
        #expect(workspace.starting == nil)
        #expect(workspace.selection == nil, "it never opens by itself")
    }

    @Test func aServerWithoutItsTasksStillConnects() {
        let workspace = makeWorkspace()
        let host = server()
        workspace.handle(.inventory(online: true, tasks: [], complete: false), from: host)
        #expect(workspace.isConnecting)
        workspace.handle(.inventory(online: true, tasks: [], complete: true), from: host)
        #expect(!workspace.isConnecting)
    }

    @Test func foldingGoesOnWithTheOpenTerminal() {
        let workspace = makeWorkspace()
        workspace.handle(.inventory(online: true, tasks: [asking("a")]), from: server())
        #expect(!workspace.full)
        workspace.wide = true
        #expect(workspace.selection == workspace.terminals[0].id)
        workspace.wide = false
        #expect(workspace.full)
        workspace.selection = nil
        #expect(!workspace.full, "no empty screen after its terminal closed")
        workspace.wide = true
        workspace.selection = nil
        workspace.wide = false
        #expect(!workspace.full, "without a terminal beside it, the list stays")
    }

    @Test func aNewSizeKeepsTheLinesUntilTheNextOnesCome() {
        let workspace = makeWorkspace()
        workspace.isSample = false
        let host = server()
        workspace.handle(.inventory(online: true, tasks: [asking("a")], api: 2), from: host)
        workspace.open(workspace.terminals[0])
        workspace.fit(Grid(cols: 67, rows: 31))
        let target = Target(id: "a", host: 1, stream: 1)
        workspace.handle(.frame(Snapshot(target: target, rows: [], bg: 0, cols: 67)), from: host)
        workspace.fit(Grid(cols: 45, rows: 32))
        #expect(workspace.frame?.cols == 67 && workspace.fitted && !workspace.settled)
        workspace.handle(.frame(Snapshot(target: target, rows: [], bg: 0, cols: 45)), from: host)
        #expect(workspace.fitted && workspace.settled)
        // A desktop took it back.
        workspace.handle(.frame(Snapshot(target: target, rows: [], bg: 0, cols: 120)), from: host)
        #expect(!workspace.fitted)
    }

    @Test func whatHeStartedByVoiceStandsWithTheOtherTasks() {
        let workspace = makeWorkspace()
        var question = asking("a")
        question.spoken = true
        var work = task("b", .running)
        work.spoken = true
        workspace.handle(.inventory(online: true, tasks: [question, work, asking("c")]), from: server())
        let ids = workspace.terminals.map(\.id)
        #expect(workspace.families(in: .waiting).map(\.root.id) == [ids[0], ids[2]])
        #expect(workspace.families(in: .running).map(\.root.id) == [ids[1]])
    }

    @Test func voiceNotesGoToTheServerThatTakesThem() {
        let defaults = UserDefaults(suiteName: UUID().uuidString)!
        let hosts = [server(), server()]
        let workspace = Workspace(defaults: defaults)
        workspace.isSample = true
        workspace.servers = hosts
        #expect(workspace.dropServer == nil)
        workspace.handle(.inventory(online: true, tasks: []), from: hosts[0])
        workspace.handle(.inventory(online: true, tasks: [], drops: true), from: hosts[1])
        workspace.handle(.inventory(online: true, tasks: []), from: hosts[0])
        #expect(workspace.dropServer == hosts[1])
        defaults.set(try? JSONEncoder().encode(hosts), forKey: "servers")
        #expect(Workspace(defaults: defaults).dropServer == hosts[1], "also after iOS starts the app in the background")
        workspace.handle(.inventory(online: true, tasks: []), from: hosts[1])
        #expect(workspace.dropServer == nil, "it takes none anymore")
        workspace.handle(.inventory(online: true, tasks: [], drops: true), from: hosts[1])
        workspace.remove(hosts[1])
        #expect(workspace.dropServer == nil)
    }

    @Test func anUpdateKeepsTheOrderOfTheServers() {
        let workspace = makeWorkspace()
        let hosts = [server(), server(), server()]
        workspace.servers = hosts
        for index in [2, 0, 1, 0, 1] {
            workspace.handle(.inventory(online: true, tasks: [asking("\(index)")]), from: hosts[index])
        }
        #expect(workspace.asking.map(\.title) == ["0", "1", "2"])
    }

    @Test func aRefusedReplyKeepsEverythingHeWantedToSend() {
        let workspace = makeWorkspace()
        let host = server()
        workspace.handle(.inventory(online: true, tasks: [asking("a")]), from: host)
        let item = workspace.terminals[0]
        let attached = Attachments(voice: .init(audio: Data([1, 2]), length: 3))
        workspace.selection = item.id
        for accepted in [false, true] {
            workspace.drafts[item.id] = "Look"
            workspace.attached[item.id] = attached
            workspace.pending[item.id] = Request(op: .answer, id: "a", text: "Look", files: attached.files.map(Carried.whole),
                                                 question: item.question)
            workspace.handle(.result(id: "a", accepted: accepted, changed: !accepted), from: host)
            #expect((workspace.drafts[item.id] == nil) == accepted)
            #expect((workspace.attached[item.id] == nil) == accepted)
            #expect((workspace.error == nil) == accepted)
            workspace.error = nil
        }
    }

    @Test func aReplyWaitsForTheNextConnection() throws {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        let host = server()
        let entries = ["a", "b"].map {
            Entry(id: $0, project: "P", title: $0, topic: "", state: .running, parent: nil, agent: true)
        }
        workspace.handle(.inventory(online: true, tasks: entries, api: 4), from: host)
        let item = workspace.terminals[0]
        workspace.selection = item.id
        let picture = Snapshot(target: Target(id: "a", host: 1, stream: 1), rows: [], bg: 0)
        workspace.handle(.frame(picture), from: host)
        workspace.hear(.lost, from: host)
        #expect(workspace.status[host.id] == .reconnecting)
        #expect(workspace.frame != nil, "he can go on reading")
        #expect(!workspace.takesKeys(item), "a key would mean another picture by then")

        workspace.drafts[item.id] = "Go on"
        workspace.reply(to: item)
        let request = try #require(workspace.pending[item.id])
        #expect(request.ticket != nil && request.agent == true && request.id == "a")
        #expect(!workspace.reaches(item), "once is enough")

        // The bridge finds the tasks again one by one.
        workspace.hear(.opened, from: host)
        workspace.handle(.inventory(online: true, tasks: [entries[1]], complete: false, api: 4), from: host)
        #expect(workspace.terminals.count == 2)
        #expect(workspace.selection == item.id)
        #expect(workspace.pending[item.id] != nil)
        // It sees last who runs there. A shell would run his words.
        var early = entries
        early[0].agent = false
        workspace.handle(.inventory(online: true, tasks: early, complete: false, api: 4), from: host)
        #expect(workspace.pending[item.id] != nil)
        workspace.handle(.inventory(online: true, tasks: entries, api: 4), from: host)
        workspace.handle(.result(id: "a", accepted: true, ticket: UUID()), from: host)
        #expect(workspace.pending[item.id] != nil, "the answer to something else")
        workspace.handle(.result(id: "a", accepted: true, ticket: request.ticket), from: host)
        #expect(workspace.pending.isEmpty && workspace.drafts[item.id] == nil && workspace.error == nil)
    }

    @Test func aReplyDoesNotReachTheShellThatAnAgentLeft() throws {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        let host = server()
        var entry = Entry(id: "a", project: "P", title: "a", topic: "", state: .running, parent: nil, agent: true)
        workspace.handle(.inventory(online: true, tasks: [entry], api: 4), from: host)
        let item = workspace.terminals[0]
        workspace.selection = item.id
        workspace.handle(.frame(Snapshot(target: Target(id: "a", host: 1, stream: 1), rows: [], bg: 0)), from: host)
        workspace.hear(.lost, from: host)
        workspace.drafts[item.id] = "Go on"
        workspace.reply(to: item)
        entry.agent = false
        workspace.handle(.inventory(online: true, tasks: [entry], api: 4), from: host)
        #expect(workspace.pending.isEmpty && workspace.error != nil)
        #expect(workspace.drafts[item.id] == "Go on")
        // The old picture still shows the agent.
        workspace.error = nil
        workspace.reply(to: workspace.terminals[0])
        #expect(workspace.pending.isEmpty && workspace.error != nil)
    }

    @Test func aReplyWaitsForItsPhotos() async throws {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        let host = server(), photo = Data([0xff, 0xd8, 0xff])
        workspace.handle(.inventory(online: true, tasks: [asking("a")], api: 4), from: host)
        let item = workspace.terminals[0]
        workspace.attached[item.id] = Attachments(photos: [.init(data: photo, image: UIImage())])
        workspace.reply(to: item)
        #expect(!workspace.reaches(item))
        while !workspace.isUploading { await Task.yield() }
        workspace.hear(.lost, from: host)
        workspace.hear(.opened, from: host)
        workspace.handle(.inventory(online: true, tasks: [asking("a")], api: 4), from: host)
        #expect(workspace.isUploading)
        workspace.handle(.got(Upload.id(of: photo), size: 3), from: host)
        #expect(!workspace.isUploading)
        let request = try #require(workspace.pending[item.id])
        let line = try #require(request.line.flatMap { String(data: $0, encoding: .utf8) })
        #expect(line.contains(Upload.id(of: photo).uuidString) && !line.contains(photo.base64EncodedString()))
        workspace.handle(.result(id: "a", accepted: true, ticket: request.ticket), from: host)
        #expect(workspace.attached[item.id] == nil)
    }

    @Test func closingNewTaskEndsTheUploadAndKeepsTheDraft() async throws {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        let host = server(), photo = Data([0xff, 0xd8, 0xff]), draft = workspace.composer
        workspace.handle(.inventory(online: true, tasks: [], projects: 1, api: 4), from: host)
        draft.plan = TaskPlan(host: host.id, project: "team/Studio", task: "Look")
        draft.listings[host.id] = .ready(Catalog(projects: ["team/Studio"], agents: [.claude], codexEffort: true, voice: [.claude]))
        draft.attached = Attachments(photos: [.init(data: photo, image: UIImage())])
        workspace.startTask()
        while !workspace.isUploading { await Task.yield() }
        workspace.keepDraft()
        for _ in 0..<1000 where workspace.isUploading { await Task.yield() }
        #expect(!workspace.isUploading && !draft.isBusy)
        #expect(draft.ready && draft.plan.task == "Look" && draft.attached.photos.count == 1)

        // The next try waits for its own upload.
        workspace.startTask()
        while !workspace.isUploading { await Task.yield() }
        #expect(draft.isBusy)
        workspace.handle(.got(Upload.id(of: photo), size: 3), from: host)
        for _ in 0..<1000 where draft.isBusy { await Task.yield() }
        #expect(!draft.isBusy)
    }

    @Test func anOlderBridgeNeverGetsAReplyTwice() {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        let host = server()
        workspace.handle(.inventory(online: true, tasks: [asking("a")], api: 3), from: host)
        let item = workspace.terminals[0]
        workspace.reply(to: item, with: "1. Yes")
        #expect(workspace.pending[item.id]?.ticket == nil)
        workspace.hear(.lost, from: host)
        #expect(workspace.pending.isEmpty)
        #expect(workspace.error == "Check the terminal before sending again.")
        #expect(!workspace.reaches(item))
    }

    /// A task with a subtask, and one of its own, on a bridge that can close them.
    private func closable(_ host: Server, api: Int = 6) -> (workspace: Workspace, tasks: [Entry]) {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        let tasks = [task("a", .running), task("sub", parent: "a"), task("b")]
        workspace.handle(.inventory(online: true, tasks: tasks, api: api), from: host)
        return (workspace, tasks)
    }

    private func titles(_ workspace: Workspace) -> [String] { workspace.terminals.map(\.title) }

    @Test func aClosedTaskGoesWithItsSubtasksAndComesBack() throws {
        let host = server()
        let (workspace, tasks) = closable(host)
        workspace.open(workspace.terminals[1])
        workspace.close(workspace.terminals[0])
        #expect(titles(workspace) == ["b"] && workspace.closed?.title == "a")
        #expect(workspace.selection == nil && !workspace.full, "back to the list")
        let ticket = try #require(workspace.undo)
        let line = try #require(workspace.closings[ticket]?.request?.line)
        let sent = try #require(JSONSerialization.jsonObject(with: line) as? [String: Any])
        #expect(sent.keys.sorted() == ["ids", "op", "ticket"] && sent["ids"] as? [String] == ["a", "sub"])
        // The list from just before the close.
        workspace.handle(.inventory(online: true, tasks: tasks, api: 6), from: host)
        #expect(titles(workspace) == ["b"])
        workspace.handle(.closing(ticket, undone: false, done: true), from: host)
        workspace.handle(.inventory(online: true, tasks: [tasks[2]], api: 6), from: host)

        workspace.takeBack()
        #expect(titles(workspace) == ["a", "sub", "b"] && workspace.closed == nil)
        #expect(workspace.closings[ticket]?.request?.op == .reopen)
        workspace.handle(.inventory(online: true, tasks: [tasks[2]], api: 6), from: host)
        #expect(titles(workspace) == ["a", "sub", "b"], "the server doesn't have it yet")
        workspace.handle(.closing(ticket, undone: true, done: true), from: host)
        workspace.handle(.inventory(online: true, tasks: tasks, api: 6), from: host)
        #expect(workspace.closings.isEmpty && workspace.error == nil)
        workspace.handle(.inventory(online: true, tasks: [tasks[2]], api: 6), from: host)
        #expect(titles(workspace) == ["b"], "closed on the desktop later")
    }

    @Test func aSubtaskClosesAloneAndANewerCloseTakesTheBar() throws {
        let host = server()
        let (workspace, tasks) = closable(host)
        workspace.close(workspace.terminals[1])
        let first = try #require(workspace.undo)
        #expect(titles(workspace) == ["a", "b"])
        workspace.close(workspace.terminals[1])
        #expect(titles(workspace) == ["a"] && workspace.closed?.title == "b")
        for ticket in workspace.closings.keys { workspace.handle(.closing(ticket, undone: false, done: true), from: host) }
        workspace.expire(first)
        #expect(workspace.closed?.title == "b")
        workspace.handle(.inventory(online: true, tasks: [tasks[0]], api: 6), from: host)
        workspace.takeBack()
        #expect(titles(workspace) == ["a", "b"])
    }

    @Test func aFailedCloseOrUndoSaysSo() throws {
        let host = server()
        let (workspace, tasks) = closable(host)
        workspace.close(workspace.terminals[0])
        workspace.handle(.closing(try #require(workspace.undo), undone: false, done: false), from: host)
        #expect(titles(workspace) == ["a", "sub", "b"] && workspace.closed == nil)
        #expect(workspace.error == "We couldn’t close “a”")

        workspace.error = nil
        workspace.close(workspace.terminals[0])
        let ticket = try #require(workspace.undo)
        workspace.handle(.closing(ticket, undone: false, done: true), from: host)
        workspace.handle(.inventory(online: true, tasks: [tasks[2]], api: 6), from: host)
        workspace.takeBack()
        workspace.handle(.closing(ticket, undone: true, done: false), from: host)
        #expect(titles(workspace) == ["b"] && workspace.error == "We couldn’t reopen “a”")

        workspace.error = nil
        workspace.close(workspace.terminals[0])
        workspace.handle(.closing(try #require(workspace.undo), undone: false, done: true), from: host)
        workspace.expire(try #require(workspace.undo))
        #expect(workspace.closed == nil && workspace.error == nil)
    }

    @Test func aCloseWaitsForTheNextConnection() throws {
        let host = server()
        let (workspace, tasks) = closable(host)
        workspace.hear(.lost, from: host)
        workspace.close(workspace.terminals[0])
        #expect(titles(workspace) == ["b"])
        workspace.takeBack()
        #expect(titles(workspace) == ["a", "sub", "b"] && workspace.closings.isEmpty, "it never went out")

        workspace.close(workspace.terminals[0])
        let ticket = try #require(workspace.undo)
        workspace.hear(.opened, from: host)
        workspace.handle(.inventory(online: true, tasks: [tasks[0]], complete: false, api: 6), from: host)
        #expect(workspace.closings[ticket]?.sent == false)
        workspace.handle(.inventory(online: true, tasks: tasks, api: 6), from: host)
        #expect(workspace.closings[ticket]?.sent == true && titles(workspace) == ["b"])
        // Nobody knows if it got there, so the undo has to go there too.
        workspace.hear(.lost, from: host)
        workspace.takeBack()
        #expect(workspace.closings[ticket]?.waits == true)
        workspace.hear(.opened, from: host)
        workspace.handle(.inventory(online: true, tasks: [], complete: false, api: 6), from: host)
        #expect(workspace.closings[ticket]?.waits == false, "an undo needs no list")
        workspace.handle(.inventory(online: true, tasks: [tasks[2]], api: 6), from: host)
        #expect(titles(workspace) == ["a", "sub", "b"])

        workspace.close(workspace.terminals[2])
        workspace.hear(.lost, from: host)
        workspace.expire(try #require(workspace.undo))
        #expect(titles(workspace) == ["a", "sub", "b"] && workspace.error == "We couldn’t close “b”")
    }

    @Test func anOlderBridgeOffersNoClose() {
        let (workspace, _) = closable(server(), api: 5)
        #expect(!workspace.closes(workspace.terminals[0]))
        workspace.close(workspace.terminals[0])
        #expect(titles(workspace) == ["a", "sub", "b"])
    }

    #if DEBUG && targetEnvironment(simulator)
    @Test func theSampleClosesAndUndoes() throws {
        let workspace = makeWorkspace()
        workspace.loadSample()
        let all = workspace.terminals
        workspace.close(try #require(all.first { $0.id == "search" }))
        #expect(workspace.terminals.count == all.count - 3)
        workspace.takeBack()
        #expect(workspace.terminals == all)
    }
    #endif

    @Test func theLastListIsThereAtLaunch() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let defaults = UserDefaults(suiteName: UUID().uuidString)!
        let host = server(), gone = server()
        defaults.set(try JSONEncoder().encode([host]), forKey: "servers")
        let list = PrivateFile(url: folder.appending(path: "list.json"))
        var copy = Copy()
        _ = try copy.take(Data("""
        {"n":1,"online":true,"complete":true,"order":["a","b"],"tasks":[
        {"id":"b","project":"P","title":"b","topic":"","state":"ready","tag":"tag-bbbb"},
        {"id":"a","project":"P","title":"a","topic":"","state":"waiting","tag":"tag-aaaa",
        "question":{"record":"ask","text":"Ship it?","choices":["Yes"]}}]}
        """.utf8))
        try list.write([host.id: copy, gone.id: copy])

        let workspace = Workspace(defaults: defaults, directory: folder)
        #expect(workspace.terminals.map(\.title) == ["a", "b"], "without the server that he removed")
        workspace.wide = true
        #expect(workspace.selection == nil, "the question may have its answer by now")
        workspace.resume()
        #expect(workspace.status[host.id] == .reconnecting)
        workspace.hear(.opened, from: host)
        workspace.handle(.inventory(online: true, tasks: [], complete: false, api: 7), from: host)
        #expect(workspace.terminals.count == 2, "the bridge still looks for the tasks")

        // He leaves before the list is here.
        workspace.rest()
        let kept: [UUID: Copy] = try #require(try list.read())
        #expect(kept.keys.map(\.self) == [host.id] && kept[host.id]?.tags == "tag-aaaatag-bbbb")

        workspace.handle(.inventory(online: true, tasks: [task("b"), asking("c")], api: 7), from: host)
        #expect(workspace.terminals.map(\.title) == ["b", "c"])
        #expect(workspace.selected?.title == "c")
        workspace.remove(host)
        workspace.resume()
        workspace.rest()
        let rest: [UUID: Copy] = try #require(try list.read())
        #expect(rest.isEmpty, "the tasks go with their server")
    }

    @Test func aPhoneThatWasLockedShowsTheListOnceHeOpensTheApp() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let defaults = UserDefaults(suiteName: UUID().uuidString)!
        let host = server()
        defaults.set(try JSONEncoder().encode([host]), forKey: "servers")
        let list = PrivateFile(url: folder.appending(path: "list.json"))
        try list.write("locked")
        let workspace = Workspace(defaults: defaults, directory: folder)
        workspace.rest()
        #expect(workspace.terminals.isEmpty)
        #expect(try list.read() == "locked", "nothing to keep yet")
        var copy = Copy()
        _ = try copy.take(Data(#"{"n":1,"online":true,"complete":true,"order":["a"],"tasks":[{"id":"a","project":"P","title":"a","topic":"","state":"ready"}]}"#.utf8))
        try list.write([host.id: copy])
        workspace.resume()
        #expect(workspace.terminals.map(\.title) == ["a"])
        workspace.remove(host)
    }

    @Test func removeOfflineServer() {
        let workspace = makeWorkspace()
        let host = server()
        let stale = host.id.uuidString + "/gone"
        workspace.servers = [host]
        workspace.pins = [stale, "other"]
        workspace.snoozes[stale] = .distantFuture
        workspace.drafts[stale] = "hello"
        workspace.remove(host)
        #expect(workspace.pins == ["other"])
        #expect(workspace.snoozes.isEmpty)
        #expect(workspace.drafts.isEmpty)
    }

    @Test func reconnectWithPartialInventory() {
        let workspace = makeWorkspace()
        let host = server()
        let task = Entry(id: "1", project: "P", title: "Task", topic: "", state: .running, parent: nil)
        workspace.handle(.inventory(online: true, tasks: [task]), from: host)
        let selected = workspace.terminals[0]
        workspace.selection = selected.id
        workspace.handle(.inventory(online: false, tasks: []), from: host)
        workspace.handle(.inventory(online: true, tasks: [], complete: false), from: host)
        #expect(workspace.selected == selected)
        workspace.handle(.inventory(online: true, tasks: [task]), from: host)
        #expect(workspace.selected == selected)
        workspace.handle(.inventory(online: true, tasks: []), from: host)
        #expect(workspace.selection == nil)
        #expect(workspace.frame == nil)
    }

    @Test(arguments: [true, false])
    func replyAndSelectionOrder(accepted: Bool) {
        for order in [[0,1,2], [0,2,1], [1,0,2], [1,2,0], [2,0,1], [2,1,0]] {
            let workspace = makeWorkspace()
            let a = server(), b = server()
            let item = Entry(id: "1", project: "P", title: "Task", topic: "", state: .running, parent: nil)
            for host in [a,b] { workspace.handle(.inventory(online: true, tasks: [item]), from: host) }
            let first = workspace.terminals[0].id, second = workspace.terminals[1].id
            let target = Target(id: "1", host: 1, stream: 1)
            workspace.selection = first
            workspace.drafts[first] = "original"
            workspace.pending[first] = Request(op: .send, target: target, text: "original")
            for action in order {
                switch action {
                case 0: workspace.selection = second
                case 1: workspace.drafts[first] = "edited"
                default:
                    workspace.handle(.result(id: "1", accepted: accepted), from: a)
                }
            }
            workspace.handle(.frame(Snapshot(target: target, rows: [], bg: 0)), from: a)
            #expect(workspace.frame == nil)
            #expect(workspace.drafts[first] == "edited")
            #expect(workspace.selection == second)
            #expect(workspace.pending.isEmpty)
            #expect((workspace.error == nil) == accepted)
        }
    }
}
