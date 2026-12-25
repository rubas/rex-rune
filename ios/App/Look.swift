import SwiftUI

/// The desktop's colours: one navy for the list and the terminals, amber only for what waits on
/// him and blue only for what he can press.
extension Color {
    static let canvas = Color(rgb: 0x0a1a29)
    static let dock = Color(rgb: 0x12273a)
    static let raised = Color(rgb: 0x1d3549)
    static let hairline = Color(rgb: 0x24394b)
    static let strong = Color(rgb: 0xe6edf3)
    static let quiet = Color(rgb: 0x93a5b5)
    static let attention = Color(rgb: 0xe9b44c)
    static let action = Color(rgb: 0x7cc4ff)
}

/// A small command beside what it acts on, with a full-height target.
struct SmallButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.footnote.weight(.semibold))
            .foregroundStyle(Color.action)
            .padding(.horizontal, 11)
            .frame(height: 30)
            .background(Color.raised.opacity(configuration.isPressed ? 0.5 : 1), in: .capsule)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
    }
}

/// The project's mark on a square of its own colour, as in the desktop's list.
struct ProjectBadge: View {
    let project: String
    var side: CGFloat = 26

    var body: some View {
        let mark = ProjectMark(project)
        Image(systemName: mark.symbol)
            .font(.system(size: side * 0.5, weight: .semibold))
            .foregroundStyle(mark.dark)
            .frame(width: side, height: side)
            .background(mark.dark.opacity(0.17), in: .rect(cornerRadius: side * 0.26))
            .accessibilityLabel(project)
    }
}
