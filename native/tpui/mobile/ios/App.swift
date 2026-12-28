import AVFoundation
import SwiftUI
import VisionKit

struct Agent: Decodable, Identifiable {
    let id, title, project, status: String
}

struct Line: Decodable, Equatable {
    let role, text: String
}

struct Snapshot: Decodable {
    var connected = false
    var agents: [Agent] = []
    var lines: [Line] = []
    var selected = ""
    var error = ""
    var loading = false
    var pending = ""
    var accepted = ""
}

@main
struct TPUI: App {
    var body: some Scene {
        WindowGroup { Home() }
    }
}

struct Home: View {
    @State private var endpoint = UserDefaults.standard.string(forKey: "endpoint") ?? "ws://127.0.0.1:6767/ws"
    @State private var password = ""
    @State private var connecting = false
    @State private var state = Snapshot()
    @State private var search = ""
    @State private var path: [String] = []
    @State private var drafts: [String: String] = [:]
    @State private var sending: String?
    @State private var scanning = false
    private let cameraError = "Camera unavailable. Allow camera access or paste a pairing link."

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if state.connected {
                    directory
                } else {
                    login
                }
            }
            .navigationDestination(for: String.self) { agent in
                conversation(agent)
            }
        }
        .onChange(of: endpoint) { drafts = [:] }
        .onChange(of: path) { _, path in
            tpui_exchange("open", path.last ?? "", "")
        }
        .sheet(isPresented: $scanning) {
            NavigationStack {
                PairingScanner { result in
                    scanning = false
                    switch result {
                    case .success(let link):
                        endpoint = link
                        state.error = ""
                    case .failure:
                        state.error = cameraError
                    }
                }
                .navigationTitle("Scan QR code")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { scanning = false }
                    }
                }
            }
        }
        .task {
            while !Task.isCancelled {
                poll()
                try? await Task.sleep(for: .milliseconds(150))
            }
        }
    }

    private func poll() {
        guard let ptr = tpui_exchange("poll", "", "") else { return }
        defer { tpui_free(ptr) }
        guard let next = try? JSONDecoder().decode(Snapshot.self, from: Data(String(cString: ptr).utf8)) else { return }
        if !next.connected {
            path = []
            connecting = false
            sending = nil
        } else if next.accepted != state.accepted, let agent = sending {
            drafts[agent] = ""
            sending = nil
        } else if !next.error.isEmpty && next.pending.isEmpty {
            sending = nil
        }
        if next.connected { password = "" }
        state = next
    }

    private func disconnect() {
        tpui_exchange("disconnect", "", "")
        state = Snapshot()
        connecting = false
        sending = nil
        search = ""
        drafts = [:]
    }

    private var login: some View {
        Form {
            Section {
                TextField("Daemon URL or pairing link", text: $endpoint)
                    .keyboardType(.URL).textInputAutocapitalization(.never)
                    .autocorrectionDisabled().disabled(connecting)
                SecureField("Password (optional)", text: $password).disabled(connecting)
            } header: {
                Label("Paseo daemon", systemImage: "server.rack")
            } footer: {
                Text(endpoint.hasPrefix("ws://") ? "Unencrypted connection. Use wss:// outside a trusted network." : "Scan or paste a Paseo pairing link, or enter a WebSocket URL.")
            }
            Section {
                if DataScannerViewController.isSupported && !connecting {
                    Button("Scan QR code", systemImage: "qrcode.viewfinder", action: scan)
                }
                Button {
                    if connecting { disconnect(); return }
                    connect()
                } label: {
                    HStack {
                        if connecting { ProgressView() }
                        Text(connecting ? "Cancel" : "Connect")
                    }.frame(maxWidth: .infinity)
                }.disabled(endpoint.isEmpty)
                if !state.error.isEmpty { Text(state.error).foregroundStyle(.red) }
            }
        }.navigationTitle("turbopaseo")
    }

    private func scan() {
        Task {
            if AVCaptureDevice.authorizationStatus(for: .video) == .notDetermined {
                _ = await AVCaptureDevice.requestAccess(for: .video)
            }
            guard DataScannerViewController.isAvailable else {
                state.error = cameraError
                return
            }
            scanning = true
        }
    }

    private func connect() {
        let input = endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let info = tpui_exchange("connection_info", input, "") else {
            state.error = "Enter a WebSocket URL or a valid Paseo pairing link"
            return
        }
        defer { tpui_free(info) }
        struct ConnectionInfo: Decodable { let remember: Bool }
        if (try? JSONDecoder().decode(ConnectionInfo.self, from: Data(String(cString: info).utf8)))?.remember == true {
            UserDefaults.standard.set(input, forKey: "endpoint")
        }
        state = Snapshot()
        connecting = true
        tpui_exchange("connect", input, password)
    }

    private var directory: some View {
        List(state.agents.filter {
            search.isEmpty || ($0.title + " " + $0.project).localizedCaseInsensitiveContains(search)
        }) { agent in
            NavigationLink(value: agent.id) {
                VStack(alignment: .leading, spacing: 5) {
                    Text(agent.title).font(.headline).lineLimit(2)
                    HStack {
                        Text(agent.project).lineLimit(1)
                        Spacer()
                        Circle().fill(agent.status == "running" ? Color.green : Color.secondary)
                            .frame(width: 7, height: 7)
                        Text(agent.status)
                    }.font(.subheadline).foregroundStyle(.secondary)
                }.padding(.vertical, 4)
            }
        }
        .overlay { if state.agents.isEmpty { ContentUnavailableView("No active agents", systemImage: "bubble.left.and.bubble.right") } }
        .navigationTitle("Agents")
        .searchable(text: $search)
        .toolbar { Button("Disconnect", systemImage: "power", action: disconnect) }
    }

    private func conversation(_ agent: String) -> some View {
        let ready = state.selected == agent
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 18) {
                    if !ready || state.loading {
                        ProgressView().frame(maxWidth: .infinity)
                    } else if state.lines.isEmpty {
                        Text("No messages yet").foregroundStyle(.secondary)
                    } else {
                        ForEach(state.lines.indices, id: \.self) { index in
                            let line = state.lines[index]
                            VStack(alignment: .leading, spacing: 4) {
                                Text(line.role).font(.caption.bold())
                                    .foregroundStyle(line.role == "You" ? Color.accentColor : Color.secondary)
                                Text(line.text).textSelection(.enabled)
                            }
                        }
                    }
                    Color.clear.frame(height: 1).id("end")
                }.padding()
            }
            .onChange(of: state.lines) { _, _ in proxy.scrollTo("end", anchor: .bottom) }
            .scrollDismissesKeyboard(.interactively)
        }
        .navigationTitle(state.agents.first { $0.id == agent }?.title ?? "Conversation")
        .navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .bottom) {
            VStack {
                if !state.error.isEmpty { Text(state.error).foregroundStyle(.red) }
                HStack {
                    TextField("Message", text: Binding(get: { drafts[agent] ?? "" }, set: { drafts[agent] = $0 }), axis: .vertical)
                        .lineLimit(1...6).textFieldStyle(.roundedBorder)
                        .disabled(sending == agent)
                    Button {
                        sending = agent
                        tpui_exchange("send", agent, drafts[agent] ?? "")
                    } label: {
                        Image(systemName: "arrow.up.circle.fill").font(.title)
                    }.accessibilityLabel("Send")
                    .disabled(!ready || sending != nil || (drafts[agent] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }.padding().background(.bar)
        }
    }
}
