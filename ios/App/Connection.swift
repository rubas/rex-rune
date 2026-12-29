import Foundation
import NIOCore
import NIOSSH
import NIOTransportServices

nonisolated struct Server: Codable, Hashable, Identifiable, Sendable {
    let id: UUID
    let address: String
    let port: Int
    let username: String
    let hostKey: String
}

nonisolated struct Entry: Decodable, Sendable {
    let id, project, title, topic: String
    let state: Terminal.State
    let parent: String?
    var session, window, repository: String?
    var question: Question?
    var watching: Bool?
    var since: String?
    var agent, voice: Bool?
    var works, spoken: Bool?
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
    case result(id: String, accepted: Bool, changed: Bool = false)
    case dropped(UUID)

    private enum Keys: CodingKey { case online, complete, tasks, paused, accepted, id, projects, catalog, data, start, api, file, bytes, changed, dropped, drops }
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
                           changed: try data.decodeIfPresent(Bool.self, forKey: .changed) ?? false)
        } else if data.contains(.dropped) {
            self = .dropped(try data.decode(UUID.self, forKey: .dropped))
        } else if data.contains(.paused) {
            self = .paused
        } else {
            self = .frame(try Snapshot(from: decoder))
        }
    }
}

nonisolated struct Request: Encodable, Sendable {
    enum Operation: String, Encodable { case show, scroll, send, key, projects, start, answer, read }
    var op: Operation
    var target: Target?
    var id: String?
    var text: String?
    var key: TerminalKey?
    var older: Bool?
    var epoch: UInt64?
    var launch: Launch?
    var files: Files?
    var cols, rows, lines: Int?
    var question: Question?
    var path, folder: String?
    var file: UUID?

    var line: Data? {
        let large = files != nil || launch?.files != nil
        guard var data = try? JSONEncoder().encode(self), data.count < (large ? 8192 : 128) * 1024 else { return nil }
        data.append(10)
        return data
    }
}

private nonisolated enum ConnectionError: Error {
    case wrongHost, disconnected, invalidResponse
}

private nonisolated final class Authentication: NIOSSHClientUserAuthenticationDelegate,
    NIOSSHClientServerAuthenticationDelegate {
    private let server: Server
    private let hostKey: NIOSSHPublicKey
    private var identity: NIOSSHPrivateKey?

    init(server: Server, identity: NIOSSHPrivateKey) throws {
        self.server = server
        self.hostKey = try NIOSSHPublicKey(openSSHPublicKey: server.hostKey)
        self.identity = identity
    }

    func validateHostKey(hostKey: NIOSSHPublicKey, validationCompletePromise: EventLoopPromise<Void>) {
        if hostKey == self.hostKey {
            validationCompletePromise.succeed(())
        } else {
            validationCompletePromise.fail(ConnectionError.wrongHost)
        }
    }

    func nextAuthenticationType(availableMethods: NIOSSHAvailableUserAuthenticationMethods,
                                nextChallengePromise: EventLoopPromise<NIOSSHUserAuthenticationOffer?>) {
        guard availableMethods.contains(.publicKey), let identity else {
            nextChallengePromise.succeed(nil)
            return
        }
        self.identity = nil
        nextChallengePromise.succeed(.init(username: server.username, serviceName: "ssh-connection",
                                           offer: .privateKey(.init(privateKey: identity))))
    }
}

private nonisolated final class Frames: ChannelInboundHandler {
    typealias InboundIn = SSHChannelData
    let output: AsyncThrowingStream<[Event], Error>.Continuation
    private var line = Data()
    private var batch: [Event] = []

    init(_ output: AsyncThrowingStream<[Event], Error>.Continuation) { self.output = output }

    func channelRead(context: ChannelHandlerContext, data: NIOAny) {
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
                batch.append(try JSONDecoder().decode(Event.self, from: line))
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
        batch.removeAll()
    }

    func channelInactive(context: ChannelHandlerContext) { output.finish() }

    func errorCaught(context: ChannelHandlerContext, error: Error) {
        output.finish(throwing: ConnectionError.disconnected)
        context.close(promise: nil)
    }
}

nonisolated struct Connection: Sendable {
    private static let group = NIOTSEventLoopGroup(loopCount: 1)
    let batches: AsyncThrowingStream<[Event], Error>
    private let transport: any Channel
    private let session: any Channel

    static func connect(to server: Server, identity: NIOSSHPrivateKey,
                        command: String = "rex-rune-mobile") async throws -> Connection {
        let channel = try await NIOTSConnectionBootstrap(group: group)
            .connectTimeout(.seconds(8))
            .channelInitializer { channel in
                channel.eventLoop.makeCompletedFuture {
                    let auth = try Authentication(server: server, identity: identity)
                    let handler = NIOSSHHandler(
                        role: .client(.init(userAuthDelegate: auth, serverAuthDelegate: auth)),
                        allocator: channel.allocator, inboundChildChannelInitializer: nil)
                    try channel.pipeline.syncOperations.addHandler(handler)
                }
            }.connect(host: server.address, port: server.port).get()
        let deadline = channel.eventLoop.scheduleTask(in: .seconds(12)) { channel.close(promise: nil) }
        defer { deadline.cancel() }
        do {
            let (batches, continuation) = AsyncThrowingStream<[Event], Error>.makeStream()
            let session: any Channel = try await channel.eventLoop.flatSubmit {
                guard let handler = try? channel.pipeline.syncOperations.handler(type: NIOSSHHandler.self) else { return channel.eventLoop.makeFailedFuture(ConnectionError.disconnected) }
                let promise = channel.eventLoop.makePromise(of: (any Channel).self)
                handler.createChannel(promise) { child, type in
                    child.setOption(ChannelOptions.autoRead, value: false).flatMapThrowing {
                        guard type == .session else { throw ConnectionError.invalidResponse }
                        try child.pipeline.syncOperations.addHandler(Frames(continuation))
                    }
                }
                return promise.futureResult
            }.get()
            try Task.checkCancellation()
            let command = SSHChannelRequestEvent.ExecRequest(command: command, wantReply: false)
            try await session.triggerUserOutboundEvent(command).get()
            return Connection(batches: batches, transport: channel, session: session)
        } catch {
            channel.close(promise: nil)
            throw error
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
        let message = SSHChannelData(type: .channel, data: .byteBuffer(ByteBuffer(bytes: data)))
        session.writeAndFlush(message).whenFailure { _ in disconnect() }
    }

    func disconnect() { transport.close(promise: nil) }
}
