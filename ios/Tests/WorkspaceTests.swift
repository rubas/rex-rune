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
        #expect(TerminalKey.navigation.map(\.rawValue) == ["arrow_left", "arrow_up", "arrow_down", "arrow_right", "enter"])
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
        // What waits comes before a pin, and right below its task.
        let family = workspace.families(in: .waiting)
        #expect(family.map(\.root) == [item])
        #expect(family.first?.children == [workspace.terminals[2], workspace.terminals[1]])
        #expect(workspace.families(in: .pinned).isEmpty)
        workspace.snoozes[item.id] = .distantFuture
        #expect(workspace.families(in: .snoozed).map(\.root) == [item])
        #expect(workspace.families(in: .waiting).isEmpty)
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

    @Test func theFirstQuestionOpensOnlyWhileTheTasksLoad() {
        let host = server()
        for (complete, opens) in [(false, true), (true, false)] {
            let workspace = makeWorkspace()
            workspace.arriving = [host.id]
            workspace.handle(.inventory(online: true, tasks: [], complete: complete), from: host)
            workspace.handle(.inventory(online: true, tasks: [asking("a")]), from: host)
            #expect(workspace.full == opens)
            #expect((workspace.selection != nil) == opens, "a later question leaves him in the list")
        }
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

    @Test func anOfflineServerEndsTheLoading() {
        let workspace = makeWorkspace()
        let off = server(), on = server()
        workspace.arriving = [off.id, on.id]
        workspace.handle(.inventory(online: false, tasks: []), from: off)
        workspace.handle(.inventory(online: true, tasks: [], complete: true), from: on)
        workspace.handle(.inventory(online: true, tasks: [asking("a")]), from: on)
        #expect(!workspace.full)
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

    @Test func whatHeStartedByVoiceKeepsItsHeading() {
        let workspace = makeWorkspace()
        let spoken = ["a", "b"].map { id in
            var entry = asking(id)
            entry.spoken = true
            return entry
        }
        let helper = Entry(id: "c", project: "P", title: "c", topic: "", state: .running, parent: "b")
        workspace.handle(.inventory(online: true, tasks: spoken + [helper, asking("d")]), from: server())
        let ids = workspace.terminals.map(\.id)
        #expect(workspace.families(in: .voice).map(\.root.id) == [ids[0], ids[1]])
        #expect(workspace.families(in: .waiting).map(\.root.id) == [ids[3]])
        #expect(workspace.asking.count == 3, "a question in it still counts")
        workspace.pins = [ids[0]]
        workspace.snoozes[ids[1]] = .distantFuture
        #expect(workspace.families(in: .voice).isEmpty)
        #expect(workspace.families(in: .snoozed).map(\.root.id) == [ids[1]])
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
