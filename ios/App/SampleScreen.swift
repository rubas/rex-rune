#if DEBUG && targetEnvironment(simulator)
import Foundation

extension Workspace {
    /// A coding agent's screen as it draws it for a terminal of this width.
    static func agentScreen(columns: Int, asked: String? = nil, said: String = "", question: Question? = nil) -> [[Run]] {
        let ink: UInt32 = 0xd7dae0, dim: UInt32 = 0x8b93a1, blue: UInt32 = 0x7aa2f7, green: UInt32 = 0x9ece6a, bg: UInt32 = 0x0a1a29
        typealias Word = (text: String, fg: UInt32, bold: Bool, link: String?)
        var rows: [[Run]] = []
        func run(_ word: Word) -> Run {
            Run(text: word.text, fg: word.fg, bg: bg, bold: word.bold, link: word.link)
        }
        func say(_ mark: String, _ color: UInt32, _ words: [Word]) {
            var line = [run((mark, color, false, nil))], used = mark.count
            for word in words {
                if used + word.text.count > columns, used > mark.count {
                    rows.append(line)
                    line = [run((String(repeating: " ", count: mark.count), ink, false, nil))]
                    used = mark.count
                }
                line.append(run(word))
                used += word.text.count
                if used < columns { line.append(run((" ", ink, false, nil))); used += 1 }
            }
            rows.append(line)
        }
        func text(_ string: String, _ color: UInt32? = nil, bold: Bool = false) -> [Word] {
            string.split(separator: " ").map { (String($0), color ?? ink, bold, nil) }
        }
        func link(_ label: String, _ address: String) -> [Word] { [(label, blue, false, address)] }
        func gap() { rows.append([]) }
        if let asked {
            say("> ", dim, text(asked, dim))
            gap()
            for part in said.split(separator: "\n") {
                say("● ", green, text(String(part)))
                gap()
            }
        } else {
            say("> ", dim, text("Let people export shared events in their own time zone", dim))
            gap()
            say("● ", green, text("The export now writes every event with its own zone, so a call at 14:00 in Zurich stays at 14:00 for a guest in New York. Shared events are the open point. They have no owner, so I can’t tell whose zone counts."))
            gap()
            say("● ", green, text("Update", nil, bold: true) + link("src/calendar/export.ts", "/src/calendar/export.ts"))
            say("  ⎿ ", dim, text("Added 18 lines, removed 6", dim))
            gap()
            say("● ", green, text("All 214 tests pass. The preview is at") + link("https://preview.example.com/calendar", "https://preview.example.com/calendar") + text("and the change is in") + link("https://github.com/demo/atlas/pull/128", "https://github.com/demo/atlas/pull/128"))
            gap()
        }
        if let question {
            say("● ", green, text(question.text, nil, bold: true))
            gap()
            if let why = question.why {
                say("  ", ink, text(why))
                gap()
            }
            for (index, choice) in question.choices.enumerated() { say("  \(index + 1). ", ink, text(choice)) }
            gap()
        }
        rows.append([run((String(repeating: "─", count: columns), dim, false, nil))])
        rows.append([run(("› ", ink, false, nil))])
        rows.append([run((String(repeating: "─", count: columns), dim, false, nil))])
        say("  ", dim, text("opus  atlas  42% context used", dim))
        return rows
    }
}
#endif
