import SwiftUI
import Testing
@testable import RexRune

@Suite @MainActor
struct TerminalViewTests {
    @Test func chromeFollowsTheHostBackground() {
        #expect(TerminalView.scheme(for: 0x282c34) == .dark)
        #expect(TerminalView.scheme(for: 0xf6f6f3) == .light)
    }

    private func screen(_ lines: [String], cursor: [Int]) -> Snapshot {
        Snapshot(target: Target(id: "b", host: 1, stream: 2),
                 rows: lines.map { [Run(text: $0, fg: 1, bg: 0, bold: false)] }, bg: 0, cursor: cursor, cols: 20)
    }

    @Test(arguments: [
        // Claude Code, Codex, a draft, a list of choices and a shell.
        (["Which day?", "", "────────", "❯  ", "────────", "  opus"], [2, 3], 1),
        (["Which day?", "", "", "› Ask Codex", "", "  gpt"], [2, 3], 1),
        (["Which day?", "", "────────", "❯ Tues", "────────", "  opus"], [6, 3], 6),
        (["Run it?", "", "❯ 1. Yes", "  2. No", "", ""], [2, 2], 4),
        (["Done", "$ ", "", ""], [2, 1], 2)
    ])
    func onlyAnEmptyPromptGivesWay(lines: [String], cursor: [Int], left: Int) {
        let frame = screen(lines, cursor: cursor)
        #expect(frame.lines(promptless: true).count == left)
        #expect(frame.lines(promptless: false).count >= left)
    }

    @Test func aQuestionCountsAsShownAcrossLines() {
        let frame = screen(["● 👉 Which day should", "  it go out?"], cursor: [0, 0])
        #expect(frame.shows("Which day should it go out?", in: 2, promptless: true))
        #expect(!frame.shows("Which day should it come back?", in: 2, promptless: true))
        #expect(!frame.shows("Which day should it go out?", in: 1, promptless: true), "its first line is cut off")
    }

    @Test func revealUsesVisibleGridAndRespectsManualPanning() {
        let target = Target(id: "b", host: 1, stream: 2)
        let rows = Array(repeating: [Run](), count: 40)
        var frame = Snapshot(target: target, rows: rows, bg: 0, cursor: [97, 39], cols: 98)
        var viewport = ScrollGeometry(
            contentOffset: CGPoint(x: 0, y: -82),
            contentSize: CGSize(width: 996, height: 816),
            contentInsets: EdgeInsets(top: 82, leading: 0, bottom: 0, trailing: 84),
            containerSize: CGSize(width: 382, height: 510)
        )
        #expect(viewport.terminalOffset(for: frame) == CGPoint(x: 614, y: 306))
        viewport.containerSize.height = 279
        #expect(viewport.terminalOffset(for: frame) == CGPoint(x: 614, y: 537))

        viewport.contentOffset = CGPoint(x: 300, y: 180)
        frame.cursor = [40, 20]
        #expect(viewport.terminalOffset(for: frame) == nil)
        frame.cursor = [0, 0]
        #expect(viewport.terminalOffset(for: frame) == .zero)
    }
}
