#if DEBUG && targetEnvironment(simulator)
import Foundation

extension Workspace {
    static let said = [
        "migrate": "The migration adds one column with a default, so no row gets rewritten.\nOn a copy of staging it took 20 seconds and every page kept working.",
        "prices": "The three plans share one table now, and the yearly price shows first.\nThe page needs a word for the biggest plan.",
        "import": "Batches of 500 fail on two files with Windows line endings.\nI can convert them on import or reject them with a clear message.",
        "folders": "Search looks inside folders now. A search over 12,000 names takes 9 ms.\nBoth screens show the folder under the name. The change is ready to merge.",
        "archive": "The next unread thread opens after you archive one, and Undo brings you back.\nI tried it with 40 threads on both layouts.",
        "keys": "Control and a number jumps to that tab in the current project only.",
        "docs": "The setup guide matches version 3 now. I ran every command in it."
    ]

    static let samplePage = Data("""
        <!doctype html><meta name=viewport content="width=device-width"><style>:root{color-scheme:light dark}body{font:17px -apple-system;margin:24px;line-height:1.5}
        h1{font-size:26px}td{padding:8px 20px 8px 0}</style><h1>Shared events</h1><p>The same call in both exports.</p>
        <table><tr><td>Local time<td>14:00 in Zurich<tr><td>UTC<td>13:00Z</table>
        """.utf8)

    func sampleFrame(_ id: Terminal.ID) -> Snapshot? {
        guard let item = terminals.first(where: { $0.id == id }), composer.hosts.contains(where: { $0.id == item.server })
        else { return nil }
        let columns = fits ? grid?.cols ?? 45 : 150
        let rows = id == "export" ? Self.agentScreen(columns: columns, question: item.question) : Self.agentScreen(
            columns: columns, asked: item.topic, said: Self.said[id] ?? "I’m on it.", question: item.question)
        return Snapshot(target: Target(id: id, host: 0, stream: 0), rows: rows, bg: 0x0a1a29,
                        cursor: [2, rows.count - 3], cols: columns)
    }

    func loadSample() {
        isSample = true
        let laptop = UUID(), build = UUID()
        composer.hosts = [.init(id: laptop, name: "laptop"), .init(id: build, name: "build")]
        let projects = ["demo/Atlas", "demo/Studio", "demo/Inbox", "demo/Website", "demo/Design tools", "demo/Notes"]
        let catalog = Catalog(projects: projects, agents: Harness.allCases, codexEffort: true, voice: Harness.allCases)
        composer.listings = [laptop: .ready(catalog), build: .ready(catalog)]
        composer.plan.host = laptop
        composer.plan.project = projects[0]
        composer.plan.recents = projects.prefix(3).map { .init(server: laptop, project: $0) }
        func row(_ id: String, _ project: String, _ title: String, _ topic: String,
                 _ state: Terminal.State = .ready, parent: String? = nil,
                 ago minutes: Double = 5, question: Question? = nil, watching: Bool = false, beside: Bool = false, spoken: Bool = false) -> Terminal {
            Terminal(id: id, server: project == "Studio" ? build : laptop, host: project == "Studio" ? "build" : "laptop", project: project,
                     title: title, topic: topic, state: state, parent: parent,
                     question: question, watching: watching, since: .now.addingTimeInterval(-60 * minutes),
                     agent: true, voice: true, works: beside, beside: beside,
                     result: state == .ready ? "\(minutes)" : nil, spoken: spoken)
        }
        terminals = [
            row("search", "Atlas", "Improve project search", "Show exact matches before recent projects", .running, ago: 12),
            row("typos", "Atlas", "Test typo matching", "Find a project with a missing letter", .running, parent: "search", ago: 9),
            row("recent", "Atlas", "Check recent results", "Keep the order of recent projects", parent: "search", ago: 3),
            row("keys", "Studio", "Keyboard shortcuts", "Move between tabs without switching projects", ago: 47),
            row("export", "Atlas", "Calendar exports", "Use local time or UTC for shared events?", .waiting, ago: 2, question: Question(
                record: "ask", text: "Which time zone should shared events use?",
                why: "They have no owner, so I can’t tell whose zone counts.", page: "/demo/zones.html",
                choices: ["Local time of each guest", "UTC in every export", "Ask when exporting"])),
            row("folders", "Studio", "Search folder names", "Search inside folders as well as project names", ago: 18),
            row("archive", "Inbox", "Empty inbox", "Open the next unread thread after archiving", ago: 130),
            row("migrate", "Website", "Plan the schema change", "Run the migration?", .waiting, ago: 21, question: Question(
                record: "ask", text: "May I run the migration on staging?",
                why: "It adds one column and takes about 20 seconds.", choices: ["Yes, run it", "Not yet"])),
            row("prices", "Website", "New pricing page", "What do we call the biggest plan?", .waiting, ago: 34, question: Question(
                record: "ask", text: "What do we call the biggest plan?", choices: ["Team", "Business", "Scale", "Studio"])),
            row("import", "Atlas", "Speed up imports", "Two files fail", .waiting, ago: 41, question: Question(
                record: "ask", text: "What should happen to files with Windows line endings?",
                why: "Two of 340 have them.", choices: ["Convert them", "Reject them"])),
            row("docs", "Docs", "Update the setup guide", "Every command runs on version 3", ago: 65),
            row("index", "Search", "Rebuild the index", "Two checks still run", .waiting, ago: 7, question: Question(
                record: "ask", text: "Can I delete the old index afterwards?", choices: ["Yes", "Keep it for a week"]), beside: true),
            row("cache", "Search", "Warm the cache", "Measure the first search of the day", .running, ago: 4),
            row("backup", "Fleet", "Test the backups", "Restore the newest one", .running, ago: 16),
            row("invoice", "Billing", "Round invoice totals", "Add the missing cases", .running, ago: 22),
            row("photos", "Notes", "Answer the supplier", "Waits for a reply", .running, ago: 95, watching: true),
            row("receipt", "Billing", "Send receipts by email", "Adding the email to the checkout", .running, ago: 1, spoken: true),
            row("hours", "Website", "Holiday opening hours", "The page shows the new hours", ago: 6, spoken: true),
            row("icons", "Studio", "Refresh the icons", "Check dark mode contrast", ago: 300)
        ]
        pins = ["keys"]
        seen = ["archive": "130.0", "docs": "65.0"]
        snoozes = ["icons": Date.now.addingTimeInterval(3600)]
    }
}
#endif
