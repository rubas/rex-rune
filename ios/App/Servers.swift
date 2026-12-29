import SwiftUI
import NIOSSH

extension Server {
    static func profile(_ line: String) -> Server? {
        let fields = line.split(whereSeparator: \.isWhitespace)
        guard fields.count >= 3 else { return nil }
        let login = fields[0].split(separator: "@", omittingEmptySubsequences: false)
        guard login.count == 2, !login[0].isEmpty, !login[1].isEmpty else { return nil }
        let key = fields[1...2].joined(separator: " ")
        guard (try? NIOSSHPublicKey(openSSHPublicKey: key)) != nil else { return nil }
        return Server(id: UUID(), address: String(login[1]), port: 22,
                      username: String(login[0]), hostKey: key)
    }
}

struct Servers: View {
    @Environment(\.dismiss) private var dismiss
    let workspace: Workspace
    @State private var address = ""
    @State private var username = ""
    @State private var port = "22"
    @State private var hostKey = ""
    @State private var invalidProfile = false
    @State private var keyError: String?
    @State private var publicKey: String?

    private var canSave: Bool {
        !username.isEmpty && !address.isEmpty && UInt16(port).map { $0 > 0 } == true &&
            (try? NIOSSHPublicKey(openSSHPublicKey: hostKey)) != nil && publicKey != nil
    }

    var body: some View {
        NavigationStack {
            Form {
                SwiftUI.Group {
                    if !workspace.servers.isEmpty {
                        Section("Servers") {
                            ForEach(workspace.servers) { server in
                                LabeledContent(server.address) {
                                    Text(workspace.status[server.id]?.rawValue ?? "Offline")
                                }
                                .swipeActions {
                                    Button("Remove", role: .destructive) { workspace.remove(server) }
                                }
                            }
                            Button("Reconnect") { workspace.connect() }
                        }
                    }
                    if let publicKey {
                        Section {
                            ShareLink("Share SSH public keys", item: publicKey)
                            DisclosureGroup("Public keys") {
                                Text(publicKey).font(.caption.monospaced()).textSelection(.enabled)
                            }
                        } footer: {
                            Text("Add both keys to your server. The first key opens your terminals and only works while your device is unlocked. The second key can only send voice notes and also works while your device is locked.")
                        }
                        Section("Add server") {
                            PasteButton(payloadType: String.self) { lines in
                                guard let line = lines.first, let profile = Server.profile(line) else {
                                    invalidProfile = true
                                    return
                                }
                                invalidProfile = false
                                address = profile.address
                                username = profile.username
                                port = String(profile.port)
                                hostKey = profile.hostKey
                            }
                            if invalidProfile {
                                Text("Paste user@host followed by the server’s public SSH key.")
                            }
                            TextField("Host", text: $address)
                                .keyboardType(.URL)
                            TextField("Username", text: $username)
                            TextField("SSH port", text: $port)
                                .keyboardType(.numberPad)
                            TextField("Server’s SSH public host key", text: $hostKey, axis: .vertical)
                                .lineLimit(1...5)
                            Button("Connect") {
                                guard canSave, let port = Int(port) else { return }
                                workspace.add(Server(id: UUID(), address: address, port: port,
                                                     username: username, hostKey: hostKey))
                                dismiss()
                            }
                            .disabled(!canSave || workspace.servers.contains {
                                $0.address == address && $0.username == username && $0.port == Int(port)
                            })
                        }
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    } else if let keyError {
                        Text(keyError)
                    }
                }
                .listRowBackground(Color.dock)
            }
            .scrollContentBackground(.hidden)
            .background(Color.canvas.ignoresSafeArea())
            .navigationTitle("Servers")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                }
            }
            .task {
                do {
                    // As lines of authorized_keys. The options hold the second key to voice notes, also on an older bridge.
                    publicKey = try [(Identity.terminals, ""), (.notes, #"restrict,command="REX_SERVER=none exec $HOME/.local/bin/rex-rune-mobile drop" "#)].map {
                        try $1 + String(openSSHPublicKey: $0.load().publicKey) + " \($0)"
                    }.joined(separator: "\n")
                } catch {
                    keyError = Identity.message(for: error)
                }
            }
        }
    }
}
