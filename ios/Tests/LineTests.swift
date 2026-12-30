import Foundation
import Testing
@testable import RexRune

@Suite @MainActor
struct LineTests {
    @Test func aSilentConnectionIsAskedAndThenReplaced() {
        let start = ContinuousClock.now
        func at(_ seconds: Double) -> ContinuousClock.Instant { start + .seconds(seconds) }
        var silence = Silence()
        #expect(silence.step(heard: at(0), now: at(9)) == .wait)
        #expect(silence.step(heard: at(0), now: at(10)) == .ask)
        #expect(silence.step(heard: at(0), now: at(14)) == .wait, "it still has time to answer")
        #expect(silence.step(heard: at(0), now: at(15)) == .replace)
        #expect(silence.step(heard: at(0), now: at(16)) == .replace)
        #expect(silence.step(heard: at(16), now: at(17)) == .wait, "the answer came late")
        #expect(silence.step(heard: at(16), now: at(26)) == .ask)
        #expect(silence.step(heard: at(27), now: at(28), hurry: true) == .ask, "the network changed")
        #expect(silence.step(heard: at(27), now: at(33)) == .replace)
    }

    @Test func aServerThatRefusesThePhoneIsNotAskedAgain() async throws {
        for (error, attempts) in [(ConnectionError.refused, 1), (.wrongHost, 1), (.disconnected, 2)] {
            var dialed = 0, ended = false
            let line = Line { @MainActor _ in
                dialed += 1
                throw error
            } tell: { change in
                switch change {
                case .refused: ended = true
                case .failed(let count): ended = count == 2
                default: Issue.record("no connection, no news")
                }
            }
            line.wake()
            while !ended { try await Task.sleep(for: .milliseconds(20)) }
            line.stop()
            #expect(dialed == attempts)
        }
    }

    @Test func aFileGoesInPartsAndGoesOnWhereItStopped() {
        let data = Data((0..<100_000).map { UInt8($0 % 251) }), id = Upload.id(of: data)
        var server = Data(), upload = Upload([data, data])
        func take(_ requests: [Request]) {
            for request in requests where request.at == server.count { server += request.bytes ?? Data() }
        }
        #expect(upload.begin().map(\.file) == [id], "the same photo goes once")
        var next = upload.got(id, 0)
        #expect(next.count == 3, "keys need room between them")
        take(next)
        take(upload.got(id, 16 * 1024))
        #expect(server.count == 4 * 16 * 1024)

        // The connection ends, and the server had less than we sent.
        server.removeLast(16 * 1024)
        #expect(upload.begin().first?.at == 0 && !upload.isDone)
        next = upload.got(id, server.count)
        while !next.isEmpty {
            take(next)
            next = upload.got(id, server.count)
        }
        #expect(server == data && upload.isDone)
    }

    @Test func thePausesGrowToAFewSeconds() {
        #expect(Line.pause(after: 0) == .zero)
        #expect(Line.pause(after: 1) >= .seconds(1))
        #expect(Line.pause(after: 50) <= .seconds(5.2))
    }
}
