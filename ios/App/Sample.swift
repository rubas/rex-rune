#if DEBUG && targetEnvironment(simulator)
import Foundation

extension Workspace {
    static let calendar = Snapshot(
        target: Target(id: "export", host: 0, stream: 0),
        rows: [
            "$ calendar export --check",
            "✓ 24 local events",
            "✓  3 shared events",
            "",
            "Choose a time zone for shared events",
            "  1. Local time",
            "  2. UTC",
            "",
            "› "
        ].map { text in
            [Run(text: text, fg: text.hasPrefix("✓") ? 0x5eead4 : 0xffffff,
                 bg: 0x282c34, bold: text.hasPrefix("$"))]
        },
        bg: 0x282c34, voice: 1
    )

    func loadSample() {
        isSample = true
        let laptop = UUID(), build = UUID()
        composer.hosts = [.init(id: laptop, name: "laptop"), .init(id: build, name: "build")]
        let projects = ["demo/Atlas", "demo/Studio", "demo/Inbox", "demo/Website", "demo/Design tools", "demo/Notes"]
        let catalog = Catalog(projects: projects, agents: Harness.allCases, codexEffort: true)
        composer.listings = [laptop: .ready(catalog), build: .ready(catalog)]
        composer.plan.host = laptop
        composer.plan.project = projects[0]
        composer.plan.recents = projects.prefix(3).map { .init(server: laptop, project: $0) }
        func row(_ id: String, _ project: String, _ title: String, _ topic: String,
                 _ state: Terminal.State = .ready, parent: String? = nil) -> Terminal {
            Terminal(id: id, server: project == "Studio" ? build : laptop, host: project == "Studio" ? "build" : "laptop", project: project,
                     title: title, topic: topic, state: state, parent: parent)
        }
        terminals = [
            row("search", "Atlas", "Improve project search", "Show exact matches before recent projects", .running),
            row("typos", "Atlas", "Test typo matching", "Find a project with a missing letter", .running, parent: "search"),
            row("recent", "Atlas", "Check recent results", "Keep the order of recent projects", parent: "search"),
            row("keys", "Studio", "Keyboard shortcuts", "Move between tabs without switching projects"),
            row("export", "Atlas", "Calendar exports", "Use local time or UTC for shared events?", .waiting),
            row("folders", "Studio", "Search folder names", "Search inside folders as well as project names"),
            row("archive", "Inbox", "Empty inbox", "Open the next unread thread after archiving"),
            row("import", "Atlas", "Speed up imports", "Split large imports into batches", .running),
            row("icons", "Studio", "Refresh the icons", "Check dark mode contrast")
        ]
        pins = ["search", "keys"]
        snoozes = ["icons": Date.now.addingTimeInterval(3600)]
    }
}
#endif
