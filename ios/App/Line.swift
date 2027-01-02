import Foundation
import NIOSSH

/// How long a connection may say nothing. A phone that leaves the network behind hears no goodbye,
/// so we have to ask.
nonisolated struct Silence {
    typealias Instant = ContinuousClock.Instant

    enum Step { case wait, ask, replace }

    static let long = Duration.seconds(10)
    static let answer = Duration.seconds(5)
    private var asked: Instant?

    /// What to do now. After a change of the network he doesn't wait for a long silence.
    mutating func step(heard: Instant, now: Instant, hurry: Bool = false) -> Step {
        if let asked, heard <= asked { return now - asked >= Self.answer ? .replace : .wait }
        asked = nil
        guard hurry || now - heard >= Self.long else { return .wait }
        asked = now
        return .ask
    }
}

/// Keeps a server connected. It dials again when the connection ends or says nothing, and keeps the
/// silent one until the next is there, because either can be the one that gets through.
final class Line {
    enum Change {
        /// A new connection. What the last one was about to do is open.
        case opened
        case batch(Batch)
        /// It says nothing, and we dial again meanwhile.
        case silent
        /// The silent connection goes on.
        case back
        case lost
        /// The count of attempts in a row that failed.
        case failed(Int)
        /// Trying again is no use.
        case refused(ConnectionError)
    }

    private(set) var link: Connection? {
        didSet { if let oldValue { last = oldValue.copy } }
    }
    /// Whether the server answers when we ask if it's still there.
    var answers = false
    /// What the server said so far, so that the next connection brings only what we missed.
    var copy: Copy { link?.copy ?? last }
    private var last: Copy
    private let dial: @Sendable (Copy) async throws -> Connection
    private let tell: (Change) -> Void
    private var silence = Silence()
    private var isSilent = false
    private var opened = ContinuousClock.now
    private var spoke = false
    private var failures = 0
    private var dialing: Task<Void, Never>?
    private var reading: Task<Void, Never>?
    private var watching: Task<Void, Never>?

    init(copy: Copy = Copy(), dial: @escaping @Sendable (Copy) async throws -> Connection, tell: @escaping (Change) -> Void) {
        last = copy
        self.dial = dial
        self.tell = tell
    }

    /// The seconds before the next attempt. The first one comes at once.
    nonisolated static func pause(after failures: Int) -> Duration {
        // Phones that lost the same server don't all come back in the same moment.
        .seconds(Double(min(failures, 4)) * .random(in: 1...1.3))
    }

    /// Now is a good time to try, because the network changed or he looks at the app again.
    func wake() {
        if watching == nil {
            watching = Task { [weak self] in
                while !Task.isCancelled {
                    self?.watch()
                    try? await Task.sleep(for: .seconds(1))
                }
            }
        }
        if let link, link.heard.duration(to: .now) < Silence.long {
            watch(hurry: true)
        } else {
            // iOS stops an app in the background, so nobody asked during this silence.
            if link != nil { fallSilent() }
            redial(at: 0)
        }
    }

    func stop() {
        [dialing, reading, watching].forEach { $0?.cancel() }
        (dialing, reading, watching) = (nil, nil, nil)
        link?.disconnect()
        link = nil
        failures = 0
    }

    private func watch(hurry: Bool = false) {
        guard let link else { return }
        if !spoke {
            // An older bridge can't answer, but each one starts with its list.
            if dialing == nil, opened.duration(to: .now) > .seconds(20) { redial(at: 0) }
            return
        }
        guard answers else { return }
        switch silence.step(heard: link.heard, now: .now, hurry: hurry) {
        case .wait: if isSilent, link.heard.duration(to: .now) < Silence.answer { comeBack() }
        case .ask: link.send(Request(op: .ping))
        case .replace:
            fallSilent()
            if dialing == nil { redial(at: failures) }
        }
    }

    private func fallSilent() {
        guard !isSilent else { return }
        isSilent = true
        tell(.silent)
    }

    private func comeBack() {
        isSilent = false
        dialing?.cancel()
        dialing = nil
        failures = 0
        tell(.back)
    }

    private func redial(at start: Int) {
        dialing?.cancel()
        dialing = Task {
            var failures = start
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: Self.pause(after: failures))
                    let next = try await dial(copy)
                    guard !Task.isCancelled else { return next.disconnect() }
                    return take(next)
                } catch {
                    guard !Task.isCancelled else { return }
                    if let error = error as? ConnectionError, error.isFinal {
                        stop()
                        return tell(.refused(error))
                    }
                    failures += 1
                    self.failures = failures
                    tell(.failed(failures))
                }
            }
        }
    }

    private func take(_ next: Connection) {
        dialing = nil
        reading?.cancel()
        link?.disconnect()
        link = next
        (silence, isSilent, spoke, opened) = (Silence(), false, false, .now)
        tell(.opened)
        reading = Task {
            next.read()
            do {
                for try await batch in next.batches {
                    guard !Task.isCancelled else { return }
                    if !batch.events.isEmpty {
                        spoke = true
                        failures = 0
                    }
                    tell(.batch(batch))
                    // The bridge sends the next changes once these are on the screen.
                    if let took = batch.took { next.send(Request(op: .took, n: took)) }
                    next.read()
                }
            } catch {}
            guard !Task.isCancelled else { return }
            link = nil
            next.disconnect()
            tell(.lost)
            // A bridge that ends before it says anything would do so again.
            if !spoke {
                failures += 1
                tell(.failed(failures))
            }
            if dialing == nil { redial(at: failures) }
        }
    }
}
