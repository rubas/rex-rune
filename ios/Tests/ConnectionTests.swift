import Foundation
import Testing
@testable import RexRune

@Suite
struct ConnectionTests {
    private func frame(_ n: Int, rows: [String], same: String) -> Data {
        let rows = rows.map { "[{\"text\":\"\($0)\",\"fg\":1,\"bg\":0,\"bold\":false}]" }.joined(separator: ",")
        return Data("{\"n\":\(n),\"target\":{\"id\":\"b\",\"host\":1,\"stream\":1},\"bg\":0,\"rows\":[\(rows)],\"same\":\(same)}".utf8)
    }

    private func texts(_ event: Event) -> [String]? {
        guard case .frame(let snapshot) = event else { return nil }
        return snapshot.rows.map { $0.map(\.text).joined() }
    }

    @Test func aPictureTakesOverTheRowsThatOnlyMoved() throws {
        var copy = Copy()
        #expect(texts(try copy.take(frame(1, rows: ["a", "b", "c"], same: "[]")).event) == ["a", "b", "c"])
        #expect(texts(try copy.take(frame(2, rows: ["d"], same: "[[0,1,2]]")).event) == ["b", "c", "d"])
        let last = try copy.take(frame(3, rows: ["x", "y"], same: "[[1,0,1],[3,2,1]]"))
        #expect(texts(last.event) == ["x", "b", "y", "d"])
        #expect(last.n == 3, "the bridge waits to hear that it is here")
    }

    @Test(arguments: ["[[0,2,2]]", "[[2,0,1]]", "[[0,-1,1]]", "[[0,0]]", "[[1,0,1],[0,1,1]]", "[[0,0,9223372036854775807]]"])
    func rowsThatThePhoneDoesNotHaveEndTheConnection(same: String) throws {
        var copy = Copy()
        _ = try copy.take(frame(1, rows: ["a", "b", "c"], same: "[]"))
        #expect(throws: (any Error).self) { try copy.take(frame(2, rows: ["d"], same: same)) }
    }

    @Test func theListKeepsTheTasksThatDidNotChange() throws {
        var copy = Copy()
        func take(_ n: Int?, _ tasks: [String: String], order: String) throws -> [String] {
            let list = tasks.sorted { $0.key < $1.key }.map {
                "{\"id\":\"\($0.key)\",\"project\":\"P\",\"title\":\"\($0.value)\",\"topic\":\"\",\"state\":\"ready\"}"
            }.joined(separator: ",")
            let number = n.map { "\"n\":\($0)," } ?? ""
            let line = "{\(number)\"online\":true,\"complete\":true,\"tasks\":[\(list)],\"order\":\(order)}"
            guard case .inventory(_, let entries, _, _, _, _) = try copy.take(Data(line.utf8)).event else { return [] }
            return entries.map(\.title)
        }
        #expect(try take(1, ["a": "A", "b": "B"], order: "[\"b\",\"a\"]") == ["B", "A"])
        #expect(try take(2, ["a": "A2"], order: "null") == ["B", "A2"])
        #expect(try take(3, ["c": "C"], order: "[\"a\",\"c\"]") == ["A2", "C"])
        #expect(throws: (any Error).self) { try take(4, [:], order: "[\"b\"]") }
        #expect(try take(nil, ["d": "D"], order: "null") == ["D"], "an older bridge sends all of them")
    }

    @Test func theBridgeAnswersACloseAndItsUndo() throws {
        let ticket = UUID()
        for (word, undone) in [("closed", false), ("reopened", true)] {
            var copy = Copy()
            let line = Data("{\"\(word)\":true,\"ticket\":\"\(ticket)\"}".utf8)
            guard case .closing(ticket, undone, true) = try copy.take(line).event else {
                Issue.record("\(word)")
                continue
            }
        }
    }

    @Test func theNextConnectionBringsOnlyWhatChanged() throws {
        func take(_ copy: inout Copy, _ n: String, _ tasks: [(String, String)], order: String) throws -> [String] {
            let list = tasks.map {
                "{\"id\":\"\($0)\",\"project\":\"P\",\"title\":\"\($1)\",\"topic\":\"\",\"state\":\"ready\",\"tag\":\"tag-\($1)\"}"
            }.joined(separator: ",")
            let line = "{\(n)\"online\":true,\"complete\":true,\"tasks\":[\(list)],\"order\":\(order)}"
            guard case .inventory(_, let entries, _, _, _, _) = try copy.take(Data(line.utf8)).event else { return [] }
            return entries.map(\.title)
        }
        var copy = Copy()
        #expect(copy.tags.isEmpty)
        _ = try take(&copy, "\"n\":1,", [("a", "AAAA"), ("b", "BBBB")], order: "[\"b\",\"a\"]")
        #expect(copy.tags == "tag-BBBBtag-AAAA")
        #expect(try take(&copy, "", [], order: "null") == [], "the bridge is there and still looks for the tasks")
        copy = try JSONDecoder().decode(Copy.self, from: JSONEncoder().encode(copy))
        #expect(copy.tags == "tag-BBBBtag-AAAA", "also after the app starts again")
        #expect(try take(&copy, "\"n\":1,", [("a", "A2A2")], order: "null") == ["BBBB", "A2A2"])
        #expect(copy.tags == "tag-BBBBtag-A2A2")
    }
}
