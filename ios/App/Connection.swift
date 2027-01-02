import Foundation
import NIOCore
import NIOSSH
import NIOTransportServices
import os

nonisolated struct Server: Codable, Hashable, Identifiable, Sendable {
    let id: UUID
    let address: String
    let port: Int
    let username: String
    let hostKey: String
}

nonisolated struct Entry: Codable, Sendable {
    let id, project, title, topic: String
    let state: Terminal.State
    let parent: String?
    var session, window, repository: String?
    var question: Question?
    var watching: Bool?
    var since: String?
    var agent, voice: Bool?
    var works, spoken, phone: Bool?
    var paused: Bool?
    var result, left: String?
    /// Stands for all of the above.
    var tag: String?
}

/// What an agent waits for, as the desktop's Answer Stack shows it.
nonisolated struct Question: Codable, Hashable, Sendable {
    let record, text: String
    var stamp, why, page: String?
    var choices: [String] = []
}

nonisolated struct Grid: Equatable, Sendable {
    let cols, rows: Int
}

nonisolated struct Target: Codable, Sendable, Equatable {
    let id: String
    let host, stream: UInt64
}

nonisolated struct Run: Decodable, Sendable {
    let text: String
    let fg, bg: UInt32
    let bold: Bool
    var link: String?
}

nonisolated struct Snapshot: Decodable, Sendable {
    let target: Target
    let rows: [[Run]]
    let bg: UInt32
    var cursor: [Int]?
    var cols: Int?
}

nonisolated enum Event: Decodable, Sendable {
    case inventory(online: Bool, tasks: [Entry], complete: Bool = true, projects: UInt64? = nil, api: Int = 1,
                   drops: Bool = false)
    case file(id: UUID, bytes: Data?)
    case projects(UInt64, Catalog?)
    case started(LaunchResult)
    case frame(Snapshot)
    case paused
    case result(id: String, accepted: Bool, changed: Bool = false, ticket: UUID? = nil)
    /// Whether a close worked, or that he took it back.
    case closing(UUID, undone: Bool, done: Bool)
    case dropped(UUID)
    /// How much the server has of a file that goes there in parts.
    case got(UUID, size: Int)
    /// The answer when we ask if the server is still there.
    case pong

    private enum Keys: CodingKey { case online, complete, tasks, paused, accepted, id, projects, catalog, data, start, api, file, bytes, changed, dropped, drops, ticket, pong, got, size, closed, reopened }
    init(from decoder: any Decoder) throws {
        let data = try decoder.container(keyedBy: Keys.self)
        if data.contains(.tasks) {
            self = .inventory(online: try data.decode(Bool.self, forKey: .online),
                              tasks: try data.decode([Entry].self, forKey: .tasks),
                              complete: try data.decode(Bool.self, forKey: .complete),
                              projects: try data.decodeIfPresent(UInt64.self, forKey: .projects),
                              api: try data.decodeIfPresent(Int.self, forKey: .api) ?? 1,
                              drops: try data.decodeIfPresent(Bool.self, forKey: .drops) ?? false)
        } else if data.contains(.file) {
            self = .file(id: try data.decode(UUID.self, forKey: .file),
                         bytes: try data.decodeIfPresent(Data.self, forKey: .bytes))
        } else if data.contains(.catalog) {
            self = .projects(try data.decode(UInt64.self, forKey: .catalog),
                             try data.decodeIfPresent(Catalog.self, forKey: .data))
        } else if data.contains(.start) {
            self = .started(try LaunchResult(from: decoder))
        } else if data.contains(.accepted) {
            self = .result(id: try data.decode(String.self, forKey: .id),
                           accepted: try data.decode(Bool.self, forKey: .accepted),
                           changed: try data.decodeIfPresent(Bool.self, forKey: .changed) ?? false,
                           ticket: try data.decodeIfPresent(UUID.self, forKey: .ticket))
        } else if data.contains(.closed) {
            self = .closing(try data.decode(UUID.self, forKey: .ticket), undone: false,
                            done: try data.decode(Bool.self, forKey: .closed))
        } else if data.contains(.reopened) {
            self = .closing(try data.decode(UUID.self, forKey: .ticket), undone: true,
                            done: try data.decode(Bool.self, forKey: .reopened))
        } else if data.contains(.got) {
            self = .got(try data.decode(UUID.self, forKey: .got), size: try data.decode(Int.self, forKey: .size))
        } else if data.contains(.dropped) {
            self = .dropped(try data.decode(UUID.self, forKey: .dropped))
        } else if data.contains(.paused) {
            self = .paused
        } else if data.contains(.pong) {
            self = .pong
        } else {
            self = .frame(try Snapshot(from: decoder))
        }
    }
}

/// What the bridge sends, put together with what the phone has already. A bridge from before that
/// sends everything each time, without a number.
nonisolated struct Copy: Codable, Sendable {
    private var entries: [String: Entry] = [:]
    private var order: [String] = []
    private var rows: [[Run]] = []

    /// What outlives the app. The rows belong to one connection.
    private enum CodingKeys: CodingKey { case entries, order }

    var tasks: [Entry] { order.compactMap { entries[$0] } }

    private struct Message: Decodable {
        let event: Event
        let n: UInt64?
        let order: [String]?
        /// Rows of the last picture: where they go, where they were and how many.
        let same: [[Int]]?

        private enum Keys: CodingKey { case n, order, same }
        init(from decoder: any Decoder) throws {
            event = try Event(from: decoder)
            let data = try decoder.container(keyedBy: Keys.self)
            n = try data.decodeIfPresent(UInt64.self, forKey: .n)
            order = try data.decodeIfPresent([String].self, forKey: .order)
            same = try data.decodeIfPresent([[Int]].self, forKey: .same)
        }
    }

    /// The tags of the tasks, so that the next connection brings only what we missed. An older bridge
    /// gives them none, or doesn't look at them.
    var tags: String { order.compactMap { entries[$0]?.tag }.joined() }

    /// The event, and the number of its message if the bridge waits to hear that it is here.
    mutating func take(_ line: Data) throws -> (event: Event, n: UInt64?) {
        let message = try JSONDecoder().decode(Message.self, from: line)
        guard let n = message.n else { return (message.event, nil) }
        var event = message.event
        switch event {
        case .inventory(let online, let changed, let complete, let projects, let api, let drops):
            for entry in changed { entries[entry.id] = entry }
            if let order = message.order {
                self.order = order
                let ids = Set(order)
                entries = entries.filter { ids.contains($0.key) }
            }
            let tasks = self.tasks
            guard tasks.count == order.count else { throw ConnectionError.invalidResponse }
            event = .inventory(online: online, tasks: tasks, complete: complete, projects: projects, api: api,
                               drops: drops)
        case .frame(let snapshot):
            rows = try rows(with: snapshot.rows, same: message.same ?? [])
            event = .frame(Snapshot(target: snapshot.target, rows: rows, bg: snapshot.bg, cursor: snapshot.cursor,
                                    cols: snapshot.cols))
        default: break
        }
        return (event, n)
    }

    private func rows(with new: [[Run]], same: [[Int]]) throws -> [[Run]] {
        var next = new[...], all: [[Run]] = []
        for part in same {
            guard part.count == 3, part[0] >= all.count, part[0] - all.count <= next.count,
                  part[1] >= 0, part[2] > 0, part[1] <= rows.count, part[2] <= rows.count - part[1]
            else { throw ConnectionError.invalidResponse }
            let between = part[0] - all.count
            all += next.prefix(between)
            next = next.dropFirst(between)
            all += rows[part[1] ..< part[1] + part[2]]
        }
        return all + next
    }
}

nonisolated struct Request: Encodable, Sendable {
    enum Operation: String, Encodable { case show, scroll, send, key, projects, start, answer, read, took, ping, part, close, reopen }
    var op: Operation
    var target: Target?
    var id: String?
    /// The task to close, then its subtasks.
    var ids: [String]?
    var text: String?
    var key: TerminalKey?
    var older: Bool?
    var epoch: UInt64?
    var launch: Launch?
    var files: Carried?
    var cols, rows, lines: Int?
    var question: Question?
    var path, folder: String?
    var file: UUID?
    var n: UInt64?
    var at: Int?
    var bytes: Data?
    /// The same when we send a reply or a close again, so that it happens once.
    var ticket: UUID?
    /// Whether an agent had the terminal when he replied.
    var agent: Bool?

    var line: Data? {
        let large = files != nil || launch?.files != nil
        guard var data = try? JSONEncoder().encode(self), data.count < (large ? 8192 : 128) * 1024 else { return nil }
        data.append(10)
        return data
    }
}

nonisolated enum ConnectionError: Error {
    case wrongHost, refused, disconnected, invalidResponse

    /// Whether the next attempt would end the same way.
    var isFinal: Bool { self == .wrongHost || self == .refused }
}

private nonisolated final class Authentication: NIOSSHClientUserAuthenticationDelegate,
    NIOSSHClientServerAuthenticationDelegate {
    private let server: Server
    private let hostKey: NIOSSHPublicKey
    private var identity: NIOSSHPrivateKey?
    private let reason: OSAllocatedUnfairLock<ConnectionError?>

    init(server: Server, identity: NIOSSHPrivateKey, reason: OSAllocatedUnfairLock<ConnectionError?>) throws {
        self.reason = reason
        self.server = server
        self.hostKey = try NIOSSHPublicKey(openSSHPublicKey: server.hostKey)
        self.identity = identity
    }

    func validateHostKey(hostKey: NIOSSHPublicKey, validationCompletePromise: EventLoopPromise<Void>) {
        if hostKey == self.hostKey {
            validationCompletePromise.succeed(())
        } else {
            reason.withLock { $0 = .wrongHost }
            validationCompletePromise.fail(ConnectionError.wrongHost)
        }
    }

    func nextAuthenticationType(availableMethods: NIOSSHAvailableUserAuthenticationMethods,
                                nextChallengePromise: EventLoopPromise<NIOSSHUserAuthenticationOffer?>) {
        guard availableMethods.contains(.publicKey), let identity else {
            reason.withLock { $0 = .refused }
            nextChallengePromise.succeed(nil)
            return
        }
        self.identity = nil
        nextChallengePromise.succeed(.init(username: server.username, serviceName: "ssh-connection",
                                           offer: .privateKey(.init(privateKey: identity))))
    }
}

nonisolated struct Batch: Sendable {
    var events: [Event] = []
    /// The last message that the bridge waits to hear about.
    var took: UInt64?
}

private nonisolated final class Frames: ChannelInboundHandler {
    typealias InboundIn = SSHChannelData
    let output: AsyncThrowingStream<Batch, Error>.Continuation
    private let heard: OSAllocatedUnfairLock<ContinuousClock.Instant>
    private let copy: OSAllocatedUnfairLock<Copy>
    private var line = Data()
    private var batch = Batch()

    init(_ output: AsyncThrowingStream<Batch, Error>.Continuation,
         heard: OSAllocatedUnfairLock<ContinuousClock.Instant>, copy: OSAllocatedUnfairLock<Copy>) {
        self.output = output
        self.heard = heard
        self.copy = copy
    }

    func channelRead(context: ChannelHandlerContext, data: NIOAny) {
        heard.withLock { $0 = .now }
        let message = unwrapInboundIn(data)
        guard message.type == .channel, case .byteBuffer(let bytes) = message.data else { return }
        do {
            let input = bytes.readableBytesView
            var start = input.startIndex
            while start < input.endIndex {
                let end = input[start...].firstIndex(of: 10) ?? input.endIndex
                guard line.count + (end - start) <= 8 * 1024 * 1024 else { throw ConnectionError.invalidResponse }
                line.append(contentsOf: input[start..<end])
                guard end < input.endIndex else { break }
                let message = try copy.withLock { [line] in try $0.take(line) }
                batch.events.append(message.event)
                if let n = message.n { batch.took = n }
                line.removeAll(keepingCapacity: true)
                start = end + 1
            }
        } catch {
            output.finish(throwing: ConnectionError.invalidResponse)
            context.close(promise: nil)
        }
    }

    func channelReadComplete(context: ChannelHandlerContext) {
        output.yield(batch)
        batch = Batch()
    }

    func channelInactive(context: ChannelHandlerContext) { output.finish() }

    func errorCaught(context: ChannelHandlerContext, error: Error) {
        output.finish(throwing: ConnectionError.disconnected)
        context.close(promise: nil)
    }
}

nonisolated struct Connection: Sendable {
    private static let group = NIOTSEventLoopGroup(loopCount: 1)
    let batches: AsyncThrowingStream<Batch, Error>
    private let transport: any Channel
    private let session: any Channel
    private let sign: OSAllocatedUnfairLock<ContinuousClock.Instant>
    private let kept: OSAllocatedUnfairLock<Copy>

    /// What the phone has, for the next connection.
    var copy: Copy { kept.withLock { $0 } }

    /// When the connection last did something, also in the middle of a large message.
    var heard: ContinuousClock.Instant { sign.withLock { $0 } }

    static func connect(to server: Server, identity: NIOSSHPrivateKey, command: String,
                        copy: Copy = Copy()) async throws -> Connection {
        let reason = OSAllocatedUnfairLock<ConnectionError?>(initialState: nil)
        let sign = OSAllocatedUnfairLock(initialState: ContinuousClock.now)
        let kept = OSAllocatedUnfairLock(initialState: copy)
        let channel = try await NIOTSConnectionBootstrap(group: group)
            .connectTimeout(.seconds(10))
            .channelInitializer { channel in
                channel.eventLoop.makeCompletedFuture {
                    let auth = try Authentication(server: server, identity: identity, reason: reason)
                    let handler = NIOSSHHandler(
                        role: .client(.init(userAuthDelegate: auth, serverAuthDelegate: auth)),
                        allocator: channel.allocator, inboundChildChannelInitializer: nil)
                    try channel.pipeline.syncOperations.addHandler(handler)
                }
            }.connect(host: server.address, port: server.port).get()
        // The keys and the login take eight round trips, each of them seconds on a bad network.
        let deadline = channel.eventLoop.scheduleTask(in: .seconds(30)) { channel.close(promise: nil) }
        defer { deadline.cancel() }
        do {
            let (batches, continuation) = AsyncThrowingStream<Batch, Error>.makeStream()
            let session: any Channel = try await channel.eventLoop.flatSubmit {
                guard let handler = try? channel.pipeline.syncOperations.handler(type: NIOSSHHandler.self) else { return channel.eventLoop.makeFailedFuture(ConnectionError.disconnected) }
                let promise = channel.eventLoop.makePromise(of: (any Channel).self)
                handler.createChannel(promise) { child, type in
                    child.setOption(ChannelOptions.autoRead, value: false).flatMapThrowing {
                        guard type == .session else { throw ConnectionError.invalidResponse }
                        try child.pipeline.syncOperations.addHandler(Frames(continuation, heard: sign, copy: kept))
                    }
                }
                return promise.futureResult
            }.get()
            try Task.checkCancellation()
            let command = SSHChannelRequestEvent.ExecRequest(command: command, wantReply: false)
            try await session.triggerUserOutboundEvent(command).get()
            sign.withLock { $0 = .now }
            return Connection(batches: batches, transport: channel, session: session, sign: sign, kept: kept)
        } catch {
            channel.close(promise: nil)
            throw reason.withLock { $0 } ?? error
        }
    }

    // Keep SSH's receive window bounded by what the main actor has consumed.
    func read() { session.read() }

    func send(_ request: Request) {
        guard let data = request.line else {
            disconnect()
            return
        }
        sendLine(data)
    }

    func sendLine(_ data: Data) {
        for start in stride(from: 0, to: data.count, by: Self.part) {
            let part = data.dropFirst(start).prefix(Self.part)
            let message = SSHChannelData(type: .channel, data: .byteBuffer(ByteBuffer(bytes: part)))
            session.writeAndFlush(message).whenComplete { result in
                switch result {
                // The next answer waits behind a photo. As long as its parts leave, the line is good.
                case .success: if data.count > Self.part { sign.withLock { $0 = .now } }
                case .failure: disconnect()
                }
            }
        }
    }

    private static let part = 16 * 1024

    func disconnect() { transport.close(promise: nil) }
}
