import SwiftUI
import Testing
@testable import RexRune

@Suite @MainActor
struct TerminalViewTests {
    @Test func chromeFollowsTheHostBackground() {
        #expect(TerminalView.scheme(for: 0x282c34) == .dark)
        #expect(TerminalView.scheme(for: 0xf6f6f3) == .light)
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
