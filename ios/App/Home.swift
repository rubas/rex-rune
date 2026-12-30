import SwiftUI

/// The folded phone: the list, and the open terminal over it.
struct Home: View {
    @Bindable var workspace: Workspace

    var body: some View {
        Sidebar(workspace: workspace, split: false)
            .background(Color.canvas.ignoresSafeArea())
            .navigationDestination(isPresented: $workspace.full) {
                if let item = workspace.selected {
                    TerminalView(workspace: workspace, item: item)
                }
            }
    }
}

/// The tasks that need him, his pins and what is ready, over an open terminal.
struct Switcher: View {
    static let height: CGFloat = 48
    let workspace: Workspace

    var body: some View {
        let stuck = workspace.asking.filter(workspace.isStuck)
        HStack(spacing: 0) {
            // While he reads something else, what waits stays one tap away.
            if let first = stuck.first, workspace.selection != workspace.held?.id,
               workspace.selected.flatMap(workspace.question) == nil {
                Button { workspace.selection = first.id } label: {
                    Text(stuck.count, format: .number)
                        .font(.footnote.weight(.bold)).monospacedDigit()
                        .foregroundStyle(Color.canvas)
                        .frame(minWidth: 34, minHeight: 34)
                        .background(Color.attention, in: .rect(cornerRadius: 10))
                        .frame(height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.leading, 8)
                .accessibilityLabel("Needs you")
            }
            tabs
            // Beside the safe area, the strip would scroll on beneath the clock.
            Color.clear.frame(width: 1)
        }
        .frame(height: Self.height)
    }

    private var tabs: some View {
        ScrollViewReader { scroll in
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    ForEach(workspace.switcher) { item in
                        let current = item.id == workspace.selection
                        Button { workspace.selection = item.id } label: {
                            HStack(spacing: 6) {
                                ProjectBadge(project: item.project, side: 20)
                                Text(item.title)
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(current ? Color.strong : .quiet)
                                    .lineLimit(1)
                                    .frame(maxWidth: current ? 190 : 96)
                                    .fixedSize(horizontal: true, vertical: false)
                                if workspace.question(of: item) != nil {
                                    Circle().fill(Color.attention).frame(width: 7, height: 7)
                                        .accessibilityLabel("Needs you")
                                }
                            }
                            .padding(.horizontal, 8)
                            .frame(height: 34)
                            .background(current ? Color.raised : Color.dock.opacity(0.7), in: .rect(cornerRadius: 10))
                            .frame(height: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .id(item.id)
                        .accessibilityAddTraits(current ? .isSelected : [])
                    }
                }
                .padding(.leading, 8)
                .padding(.trailing, 20)
            }
            .scrollIndicators(.hidden)
            .frame(height: Self.height)
            .clipped()
            .mask {
                HStack(spacing: 0) {
                    LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: 8)
                    Color.black
                    LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: 20)
                }
            }
            .onChange(of: workspace.selection, initial: true) { _, id in
                withAnimation { scroll.scrollTo(id, anchor: .center) }
            }
        }
    }
}
