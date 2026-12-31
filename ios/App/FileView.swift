import Network
import SwiftUI
import UniformTypeIdentifiers
import WebKit

struct RemoteFile: Identifiable, Hashable {
    let item: Terminal
    let path: String
    var id: String { item.id + path }
    var name: String { path.split(separator: "/").last.map(String.init) ?? path }
}

/// A page, a picture or a text that an agent names, read from the agent's own machine.
struct FileView: View {
    let workspace: Workspace
    let file: RemoteFile
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            FilePage(workspace: workspace, file: file)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(file.name)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close", systemImage: "xmark") { dismiss() }
                    }
                }
        }
    }
}

struct FilePage: View {
    let workspace: Workspace
    let file: RemoteFile
    @State private var page: WebPage?
    @State private var missing = false

    var body: some View {
        SwiftUI.Group {
            if missing {
                ContentUnavailableView("We couldn’t open this file", systemImage: "doc.questionmark",
                                       description: Text(file.path))
            } else if let page {
                // A preview would load the link's page as soon as he holds the link.
                WebView(page).webViewLinkPreviews(.disabled)
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: file) {
            missing = false
            var configuration = Self.offline
            configuration.urlSchemeHandlers[URLScheme("rex-file")!] = Files(workspace: workspace, file: file) {
                missing = true
            }
            let page = WebPage(configuration: configuration, navigationDecider: Links())
            self.page = page
            var address = URLComponents()
            address.scheme = "rex-file"
            address.host = "file"
            address.path = file.path
            page.load(address.url)
        }
    }

    /// A page reaches no host.
    static var offline: WebPage.Configuration {
        var configuration = WebPage.Configuration()
        configuration.websiteDataStore = .nonPersistent()
        // WebKit looks up and connects to a host that the page names, even if it may not go there.
        configuration.websiteDataStore.proxyConfigurations =
            [ProxyConfiguration(socksv5Proxy: .hostPort(host: "127.0.0.1", port: 9))]
        // A call asks the server that the page names past the proxy.
        configuration.userContentController.addUserScript(
            WKUserScript(source: "delete window.RTCPeerConnection", injectionTime: .atDocumentStart, forMainFrameOnly: false))
        return configuration
    }

    /// A page stays in its folder. A tap on a web link opens it in Safari.
    struct Links: WebPage.NavigationDeciding {
        var open: (URL) async -> Void = { await UIApplication.shared.open($0) }

        func decidePolicy(for action: WebPage.NavigationAction,
                          preferences: inout WebPage.NavigationPreferences) async -> WKNavigationActionPolicy {
            guard let url = action.request.url, url.scheme != "rex-file", url.scheme != "about" else { return .allow }
            // A script can click a link too, but it presses no button.
            if action.navigationType == .linkActivated, action.buttonNumber == .primary,
               ["https", "http", "mailto"].contains(url.scheme) {
                await open(url)
            }
            return .cancel
        }
    }

    struct Files: URLSchemeHandler {
        let workspace: Workspace
        let file: RemoteFile
        let missed: () -> Void

        func reply(for request: URLRequest) -> AsyncThrowingStream<URLSchemeTaskResult, any Error> {
            AsyncThrowingStream { reply in
                Task {
                    guard let url = request.url else { return reply.finish(throwing: URLError(.badURL)) }
                    let path = url.path(percentEncoded: false)
                    let folder = file.path.prefix(through: file.path.lastIndex(of: "/") ?? file.path.startIndex)
                    let own = path == file.path
                    // No hidden file, such as .env, and no way out of the folder, which may be hidden itself.
                    guard path.hasPrefix(folder), own || !path.dropFirst(folder.count - 1).contains("/."),
                          let bytes = await workspace.read(path, in: own ? nil : String(folder), of: file.item) else {
                        if own { missed() }
                        return reply.finish(throwing: URLError(.fileDoesNotExist))
                    }
                    let type = UTType(filenameExtension: url.pathExtension)
                    let known = type?.preferredMIMEType.flatMap { type?.conforms(to: .sourceCode) == true ? nil : $0 }
                    let asset = !own || type?.conforms(to: .html) == true
                    let mime = asset ? type?.preferredMIMEType ?? "application/octet-stream" : known ?? "text/plain"
                    let headers = ["Content-Type": mime.hasPrefix("text/") ? mime + "; charset=utf-8" : mime,
                                   "Content-Length": String(bytes.count),
                                   // Its scripts can't read the other files of the folder, as on the desktop.
                                   // A page within the page stays apart, or the page would read it there.
                                   "Content-Security-Policy": "default-src rex-file: data: blob: 'unsafe-inline' 'unsafe-eval'; "
                                       + "connect-src 'none'; form-action 'none'; "
                                       + "sandbox allow-scripts allow-forms allow-modals allow-popups"
                                       + (own ? " allow-same-origin" : ""),
                                   // Only a file that is a script by its name runs as one.
                                   "X-Content-Type-Options": "nosniff",
                                   "Access-Control-Allow-Origin": "*"]
                    guard let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1",
                                                         headerFields: headers) else { return reply.finish() }
                    reply.yield(.response(response))
                    reply.yield(.data(bytes))
                    reply.finish()
                }
            }
        }
    }
}
