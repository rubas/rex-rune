import Testing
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

    @Test func pinAndSnooze() {
        let workspace = makeWorkspace()
        let host = server()
        let parent = Entry(id: "parent", project: "Project", title: "Parent", topic: "", state: .running, parent: nil)
        let child = Entry(id: "child", project: "Project", title: "Child", topic: "", state: .ready, parent: "parent")
        let waiting = Entry(id: "waiting", project: "Project", title: "Question", topic: "", state: .waiting, parent: "parent")
        workspace.handle(.inventory(online: true, tasks: [parent, child, waiting]), from: host)
        let item = workspace.terminals[0]
        workspace.pins.insert(item.id)
        #expect(workspace.rows(in: .pinned) == [item])
        #expect(workspace.children(of: item) == [workspace.terminals[1]])
        #expect(workspace.rows(in: .waiting) == [workspace.terminals[2]])
        workspace.snoozes[item.id] = .distantFuture
        #expect(workspace.rows(in: .snoozed) == [item])
        #expect(workspace.rows(in: .ready) == [workspace.terminals[1]])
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
            workspace.pending[a.id] = Request(op: .send, target: target, text: "original")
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
