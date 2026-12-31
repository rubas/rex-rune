import Foundation
import Testing
import WebKit
@testable import RexRune

@Suite @MainActor
struct FileViewTests {
    private func files() -> FilePage.Files {
        let workspace = Workspace(defaults: UserDefaults(suiteName: UUID().uuidString)!)
        workspace.isSample = true
        let item = Terminal(id: "b", host: "host", project: "Project", title: "Page", topic: "", state: .ready, parent: nil)
        return FilePage.Files(workspace: workspace, file: RemoteFile(item: item, path: "/home/me/.cache/page/index.html")) {}
    }

    private func reply(_ path: String) async throws -> HTTPURLResponse? {
        let url = URL(string: "rex-file://file" + path)!
        for try await case .response(let response) in files().reply(for: URLRequest(url: url)) {
            return response as? HTTPURLResponse
        }
        return nil
    }

    @Test(arguments: [("index.html", "text/html"), ("chart.js", "text/javascript"), ("chart.mjs", "text/javascript"),
                      ("a.css", "text/css"), ("img/a.png", "image/png"), ("prod.env", "application/octet-stream")])
    func aPageGetsTheFilesOfItsFolderAsWhatTheyAre(name: String, type: String) async throws {
        let response = try #require(try await reply("/home/me/.cache/page/" + name))
        #expect(response.mimeType == type)
        #expect(response.value(forHTTPHeaderField: "X-Content-Type-Options") == "nosniff")
    }

    @Test(arguments: [".env", ".git/config", "img/.env", "%2e%2e/other/a.png", "img%2f..%2f..%2fa.png"])
    func aPageGetsNoHiddenFileAndNoneOfAnotherFolder(name: String) async {
        await #expect(throws: URLError.self) { _ = try await reply("/home/me/.cache/page/" + name) }
    }

    private func open(_ html: String, links: FilePage.Links = .init()) async throws -> WebPage {
        let page = WebPage(configuration: FilePage.offline, navigationDecider: links)
        for try await event in page.load(html: html, baseURL: URL(string: "about:blank")!) where event == .finished { break }
        return page
    }

    @Test func aScriptOpensNoLink() async throws {
        var opened: [URL] = []
        let page = try await open("<a href='https://example.com/'>Link</a>", links: .init { opened.append($0) })
        _ = try await page.callJavaScript("document.querySelector('a').click()")
        try await Task.sleep(for: .seconds(1))
        #expect(opened.isEmpty)
    }

    @Test func aPageCallsNobodyAlsoFromAFrame() async throws {
        let page = try await open("<p>Page</p>")
        let calls = try await page.callJavaScript("""
            const frame = document.body.appendChild(document.createElement('iframe'));
            return [typeof RTCPeerConnection, typeof frame.contentWindow.RTCPeerConnection].join();
            """) as? String
        #expect(calls == "undefined,undefined")
    }
}
