import SwiftUI

// Use the desktop's basename, icon order, hash and hue. Render native SF Symbols on iOS.
struct ProjectMark {
    let symbol: String
    let dark, light: Color

    init(_ project: String) {
        let name = project.lowercased()
        let hash = Self.mix(name.utf8.reduce(0xcbf2_9ce4_8422_2325) { (h: UInt64, b) in
            (h ^ UInt64(b)) &* 0x0100_0000_01b3
        })
        let icons = ["folder", "chevron.left.forwardslash.chevron.right", "cube", "safari",
                     "arrow.triangle.branch", "square.3.layers.3d", "globe", "cylinder", "cpu",
                     "creditcard", "shield", "book.closed", "envelope", "magnifyingglass",
                     "terminal", "iphone"]
        let palette: [(UInt32, UInt32)] = [
            (0x7cc4ff, 0x0369a1), (0x5eead4, 0x0f766e), (0x93a5ff, 0x394db8), (0xfbbf24, 0xa85809),
            (0xff9e7a, 0xc2410c), (0xfb7185, 0xbe123c), (0xc0a5ff, 0x7447a6), (0x86efac, 0x15803d)
        ]
        let hue = Self.mix(hash >> 17 | hash << 47)
        let colors = palette[Int(hue % UInt64(palette.count))]
        dark = Color(rgb: colors.0)
        light = Color(rgb: colors.1)
        let parts = name.split { !$0.isASCII || !($0.isLetter || $0.isNumber) }
        let index = parts.lazy.compactMap(Self.suggestion).first ?? Int(hash % UInt64(icons.count))
        symbol = icons[index]
    }

    private static func mix(_ input: UInt64) -> UInt64 {
        let a = (input ^ (input >> 30)) &* 0xbf58_476d_1ce4_e5b9
        let b = (a ^ (a >> 27)) &* 0x94d0_49bb_1331_11eb
        return b ^ (b >> 31)
    }

    private static func suggestion(_ part: Substring) -> Int? {
        switch part {
        case "rex", "shell", "terminal", "cli": 14
        case "editor", "code", "tools", "sdk": 1
        case "studio", "design", "ui": 5
        case "inbox", "email", "mail", "mailer": 12
        case "ios", "android", "mobile", "phone": 15
        case "atlas", "maps", "map": 3
        case "db", "database", "storage", "sql", "data": 7
        case "website", "web", "site", "app": 6
        case "billing", "payment", "payments", "checkout": 9
        case "identity", "id", "auth", "security": 10
        case "docs", "documentation", "notes", "wiki": 11
        case "search", "index": 13
        case "deploy", "ci", "git": 4
        case "fleet", "infra", "server", "servers": 8
        case "package", "packages", "build": 2
        default: nil
        }
    }
}
