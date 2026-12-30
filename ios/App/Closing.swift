import Foundation

/// A task that he closed with its subtasks, until he can't take it back anymore.
struct Closing {
    let task: Terminal
    let ids: Set<Terminal.ID>
    /// What the server has to do now. Nothing once it answered.
    var request: Request?
    /// Whether that still has to go out, for the first time or again on a new connection.
    var waits = true
    /// Whether the server can know about the close.
    var sent = false
    var undone = false
    var timer: Task<Void, Never>?

    /// Whether the tasks are open as far as we know.
    var isOpen: Bool { undone == (request == nil) }
}

extension Workspace {
    /// The server holds a close as long.
    private static let undoable = Duration.seconds(60)

    /// An older bridge refuses a request that it doesn't know.
    func closes(_ item: Terminal) -> Bool {
        isSample || item.server.map { api[$0, default: 1] >= 6 } == true
    }

    /// The task in the bar with Undo.
    var closed: Terminal? { undo.flatMap { closings[$0]?.task } }

    func close(_ item: Terminal) {
        guard closes(item) else { return }
        let family = families.first { $0.id == item.id }?.all ?? [item]
        // First its terminal gets its size back.
        if family.contains(where: { $0.id == selection }) { selection = nil }
        let ticket = UUID()
        closings[ticket] = Closing(
            task: item, ids: Set(family.map(\.id)),
            request: isSample ? nil : Request(op: .close, ids: family.compactMap(\.block), ticket: ticket))
        undo = ticket
        startMinute(ticket)
        if let server = item.server { sendClosings(on: server) }
    }

    func takeBack() {
        guard let ticket = undo, let closing = closings[ticket], let server = closing.task.server else { return }
        undo = nil
        // What never left the phone needs no undo.
        guard closing.sent else { return forget(ticket) }
        closings[ticket]?.undone = true
        closings[ticket]?.request = Request(op: .reopen, ticket: ticket)
        closings[ticket]?.waits = true
        startMinute(ticket)
        sendClosings(on: server)
    }

    private func startMinute(_ ticket: UUID) {
        closings[ticket]?.timer?.cancel()
        closings[ticket]?.timer = Task {
            do { try await Task.sleep(for: Self.undoable) } catch { return }
            expire(ticket)
        }
    }

    /// The minute is over. What has no answer by now didn't work.
    func expire(_ ticket: UUID) {
        guard let closing = closings[ticket] else { return }
        if closing.request != nil {
            error = closing.undone ? "We couldn’t reopen “\(closing.task.title)”" : "We couldn’t close “\(closing.task.title)”"
        }
        forget(ticket)
        var gone = closing.isOpen ? [] : closing.ids
        // The server knows better.
        if let server = closing.task.server, let known = known[server], known.complete {
            gone = closing.ids.subtracting(known.ids)
        }
        listed.removeAll { gone.contains($0.id) }
        pins.subtract(gone)
        if let selection, gone.contains(selection) { self.selection = nil }
    }

    func forget(_ ticket: UUID) {
        closings.removeValue(forKey: ticket)?.timer?.cancel()
        if undo == ticket { undo = nil }
    }

    /// The server closed the task, or opened it again.
    func hear(_ ticket: UUID, undone: Bool, done: Bool) {
        // The answer to the close can come after he took it back.
        guard let closing = closings[ticket], closing.request != nil, closing.undone == undone else { return }
        if done { closings[ticket]?.request = nil } else { expire(ticket) }
    }

    /// Each close has its ticket, so that it happens once, also when it goes out again.
    func sendClosings(on server: UUID) {
        guard let known = known[server] else { return }
        for (ticket, closing) in closings where closing.waits && closing.task.server == server {
            // The bridge needs its list to close them, but not to open them again.
            guard let request = closing.request, known.complete || closing.undone else { continue }
            // The server's minute starts now.
            if !closing.sent { startMinute(ticket) }
            closings[ticket]?.waits = false
            closings[ticket]?.sent = true
            lines[server]?.link?.send(request)
        }
    }

    /// The server doesn't list what he closed, or not yet again. It keeps its place in case it comes back.
    func keepClosed(in list: inout [Terminal], from server: UUID, listing ids: Set<Terminal.ID>) {
        for (ticket, closing) in closings where closing.undone && closing.isOpen && closing.ids.isSubset(of: ids) {
            forget(ticket)
        }
        let kept = closings.values.reduce(into: Set()) { $0.formUnion($1.ids) }
        let last = listed.filter { $0.server == server }
        for (index, item) in last.enumerated() where kept.contains(item.id) && !list.contains(where: { $0.id == item.id }) {
            let before = Set(last[..<index].map(\.id))
            list.insert(item, at: list.lastIndex { before.contains($0.id) }.map { $0 + 1 } ?? 0)
        }
    }
}
