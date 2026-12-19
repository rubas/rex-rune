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
}

nonisolated struct Target: Codable, Sendable, Equatable {
    let id: String
    let host, stream: UInt64
}

nonisolated struct Run: Decodable, Sendable {
    let text: String
    let fg, bg: UInt32
    let bold: Bool
}

nonisolated struct Snapshot: Decodable, Sendable {
    let target: Target
    let rows: [[Run]]
    let bg: UInt32
}

nonisolated enum Event: Decodable, Sendable {
    case inventory(online: Bool, tasks: [Entry], complete: Bool = true)
    case frame(Snapshot)
    case paused
    case result(id: String, accepted: Bool)

    private enum Keys: CodingKey { case online, complete, tasks, paused, accepted, id }
    init(from decoder: any Decoder) throws {
        let data = try decoder.container(keyedBy: Keys.self)
        if data.contains(.tasks) {
            self = .inventory(online: try data.decode(Bool.self, forKey: .online),
                              tasks: try data.decode([Entry].self, forKey: .tasks),
                              complete: try data.decode(Bool.self, forKey: .complete))
        } else if data.contains(.accepted) {
            self = .result(id: try data.decode(String.self, forKey: .id),
                           accepted: try data.decode(Bool.self, forKey: .accepted))
        } else if data.contains(.paused) {
            self = .paused
        } else {
            self = .frame(try Snapshot(from: decoder))
        }
    }
}

nonisolated struct Request: Encodable, Sendable {
    enum Operation: String, Encodable { case show, scroll, send, key }
    var op: Operation
    var target: Target?
    var id: String?
    var text: String?
    var key: TerminalKey?
    var older: Bool?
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
    let output: AsyncThrowingStream<Event, Error>.Continuation
    private var line = Data()

    init(_ output: AsyncThrowingStream<Event, Error>.Continuation) { self.output = output }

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
                let event = try JSONDecoder().decode(Event.self, from: line)
                guard case .enqueued = output.yield(event) else { throw ConnectionError.invalidResponse }
                line.removeAll(keepingCapacity: true)
                start = end + 1
            }
        } catch {
            output.finish(throwing: ConnectionError.invalidResponse)
            context.close(promise: nil)
        }
    }

    func channelInactive(context: ChannelHandlerContext) { output.finish() }

    func errorCaught(context: ChannelHandlerContext, error: Error) {
        output.finish(throwing: ConnectionError.disconnected)
        context.close(promise: nil)
    }
}

nonisolated struct Connection: Sendable {
    private static let group = NIOTSEventLoopGroup(loopCount: 1)
    let events: AsyncThrowingStream<Event, Error>
    private let transport: any Channel
    private let session: any Channel

    static func connect(to server: Server, identity: NIOSSHPrivateKey) async throws -> Connection {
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
            let (events, continuation) = AsyncThrowingStream<Event, Error>.makeStream(bufferingPolicy: .bufferingOldest(16))
            let session: any Channel = try await channel.eventLoop.flatSubmit {
                guard let handler = try? channel.pipeline.syncOperations.handler(type: NIOSSHHandler.self) else { return channel.eventLoop.makeFailedFuture(ConnectionError.disconnected) }
                let promise = channel.eventLoop.makePromise(of: (any Channel).self)
                handler.createChannel(promise) { child, type in
                    child.eventLoop.makeCompletedFuture {
                        guard type == .session else { throw ConnectionError.invalidResponse }
                        try child.pipeline.syncOperations.addHandler(Frames(continuation))
                    }
                }
                return promise.futureResult
            }.get()
            let command = SSHChannelRequestEvent.ExecRequest(command: "rex-rune-mobile", wantReply: false)
            try await session.triggerUserOutboundEvent(command).get()
            return Connection(events: events, transport: channel, session: session)
        } catch {
            channel.close(promise: nil)
            throw error
        }
    }

    func send(_ request: Request) throws {
        var data = try JSONEncoder().encode(request)
        data.append(10)
        guard data.count <= 128 * 1024 else { throw ConnectionError.invalidResponse }
        let message = SSHChannelData(type: .channel, data: .byteBuffer(ByteBuffer(bytes: data)))
        session.writeAndFlush(message).whenFailure { _ in disconnect() }
    }

    func disconnect() { transport.close(promise: nil) }
}
