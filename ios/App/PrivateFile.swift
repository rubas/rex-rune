import Foundation

/// A file that stays closed while the device is locked and that no backup takes.
nonisolated struct PrivateFile {
    let url: URL

    /// Nothing if there is no file yet. Throws while the device is locked.
    func read<Content: Decodable>() throws -> Content? {
        do {
            return try JSONDecoder().decode(Content.self, from: Data(contentsOf: url))
        } catch CocoaError.fileReadNoSuchFile {
            return nil
        }
    }

    func write(_ content: some Encodable) throws {
        var directory = url.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try directory.setResourceValues(values)
        try JSONEncoder().encode(content).write(to: url, options: [.atomic, .completeFileProtection])
    }
}
