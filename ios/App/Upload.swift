import CryptoKit
import Foundation

/// Photos and recordings on their way to a server. They go in parts, so a lost connection costs one
/// part, and what he taps meanwhile doesn't wait behind the whole file.
nonisolated struct Upload {
    private struct File {
        let id: UUID
        let data: Data
        /// How much the server has, once it said so on this connection.
        var has: Int?
        var sent = 0
        /// The most it ever had, also on an earlier connection.
        var most = 0
    }

    /// Together as much as a slow connection carries in a second or two.
    private static let part = 16 * 1024, ahead = 3
    private var files: [File] = []
    /// When the server last got more of it.
    private(set) var moved = ContinuousClock.now

    init(_ contents: [Data]) {
        for data in contents where !files.contains(where: { $0.data == data }) {
            files.append(File(id: Self.id(of: data), data: data))
        }
    }

    /// The name of a file comes from what's in it. So it goes on where it stopped, also when he
    /// sends it again tomorrow or iOS ended the app.
    static func id(of data: Data) -> UUID {
        SHA256.hash(data: data).withUnsafeBytes { UUID(uuid: $0.loadUnaligned(as: uuid_t.self)) }
    }

    var isDone: Bool { files.allSatisfy { $0.has == $0.data.count } }

    /// Asks a new connection what the server has.
    mutating func begin() -> [Request] {
        for index in files.indices { (files[index].has, files[index].sent) = (nil, 0) }
        return files.map { Request(op: .part, file: $0.id, at: 0) }
    }

    /// The server has this much of a file. The next parts go out.
    mutating func got(_ id: UUID, _ size: Int) -> [Request] {
        guard let index = files.firstIndex(where: { $0.id == id }) else { return [] }
        if size > files[index].most { (files[index].most, moved) = (size, .now) }
        files[index].has = size
        files[index].sent = max(files[index].sent, size)
        var open = files.reduce(0) { $0 + $1.sent - ($1.has ?? $1.sent) }
        var next: [Request] = []
        for index in files.indices where files[index].has != nil {
            while files[index].sent < files[index].data.count, open < Self.part * Self.ahead {
                let file = files[index]
                let bytes = file.data.dropFirst(file.sent).prefix(Self.part)
                next.append(Request(op: .part, file: file.id, at: file.sent, bytes: Data(bytes)))
                files[index].sent += bytes.count
                open += bytes.count
            }
        }
        return next
    }
}

/// The files of a message. A bridge from before the parts takes them whole.
nonisolated enum Carried: Encodable, Sendable {
    case whole(Files), parts(Files)

    var files: Files {
        switch self { case .whole(let files), .parts(let files): files }
    }

    struct Name: Encodable {
        let file: UUID
        init(_ data: Data) { file = Upload.id(of: data) }
    }

    private enum Keys: CodingKey { case audio, photos }

    func encode(to encoder: any Encoder) throws {
        guard case .parts(let files) = self else { return try files.encode(to: encoder) }
        var container = encoder.container(keyedBy: Keys.self)
        try container.encodeIfPresent(files.audio.map(Name.init), forKey: .audio)
        try container.encode(files.photos.map(Name.init), forKey: .photos)
    }
}
