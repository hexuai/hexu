import AVFoundation
import SwiftUI
import VisionKit

@main
struct TPUI {
    static func main() {
        NotificationCenter.default.addObserver(
            forName: UIResponder.keyboardWillChangeFrameNotification,
            object: nil,
            queue: .main
        ) { notification in
            guard let window = appWindow(),
                  let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect
            else { return }
            let overlap = window.bounds.intersection(window.convert(frame, from: nil))
            tpui_ios_keyboard_height(overlap.isNull ? 0 : Float(overlap.height))
        }
        NotificationCenter.default.addObserver(
            forName: UIResponder.keyboardWillHideNotification,
            object: nil,
            queue: .main
        ) { _ in tpui_ios_keyboard_height(0) }
        exit(tpui_run_ios())
    }
}

private func appWindow() -> UIWindow? {
    UIApplication.shared.connectedScenes
        .compactMap { $0 as? UIWindowScene }
        .flatMap(\.windows)
        .first(where: \.isKeyWindow)
}

@objc(TPUIWindowSceneDelegate)
final class TPUIWindowSceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private static weak var sceneDelegate: TPUIWindowSceneDelegate?
    private static weak var renderView: UIView?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let bootstrap = UIWindow(windowScene: scene)
        bootstrap.rootViewController = UIViewController()
        bootstrap.rootViewController?.view.backgroundColor = .systemBackground
        window = bootstrap
        Self.sceneDelegate = self
        bootstrap.makeKeyAndVisible()
        Self.attachIfReady()
    }

    static func setRenderView(_ view: UIView) {
        renderView = view
        attachIfReady()
    }

    private static func attachIfReady() {
        guard let delegate = sceneDelegate, let scene = delegate.window?.windowScene,
              let renderWindow = renderView?.window, delegate.window !== renderWindow else { return }
        delegate.window?.isHidden = true
        renderWindow.windowScene = scene
        renderWindow.frame = scene.coordinateSpace.bounds
        delegate.window = renderWindow
        renderWindow.makeKeyAndVisible()
        showConnection()
    }
}

@_cdecl("tpui_attach_window")
func attachWindow(_ view: UnsafeMutableRawPointer) {
    let renderView = Unmanaged<UIView>.fromOpaque(view).takeUnretainedValue()
    DispatchQueue.main.async {
        TPUIWindowSceneDelegate.setRenderView(renderView)
    }
}

@_cdecl("tpui_ios_log")
func iosLog(_ bytes: UnsafePointer<UInt8>, _ length: Int) {
    NSLog("%@", String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self))
}

@_cdecl("tpui_ios_safe_area")
func safeArea(_ values: UnsafeMutablePointer<Float>) -> Bool {
    guard let window = appWindow() else { return false }
    let insets = window.safeAreaInsets
    values[0] = Float(insets.top)
    values[1] = Float(insets.left)
    values[2] = Float(insets.bottom)
    values[3] = Float(insets.right)
    return true
}

@_cdecl("tpui_show_connection")
func showConnection() {
    DispatchQueue.main.async {
        guard let root = appWindow()?.rootViewController,
              root.presentedViewController == nil else { return }
        let controller = UIHostingController(rootView: ConnectionForm())
        root.present(controller, animated: true)
    }
}

@_cdecl("tpui_read_pasteboard")
func readPasteboard(_ image: Bool, _ length: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>? {
    let data = image ? UIPasteboard.general.image?.pngData() : UIPasteboard.general.string?.data(using: .utf8)
    guard let data, !data.isEmpty, let storage = malloc(data.count) else { return nil }
    let bytes = storage.assumingMemoryBound(to: UInt8.self)
    data.copyBytes(to: bytes, count: data.count)
    length.pointee = data.count
    return bytes
}

@_cdecl("tpui_write_pasteboard")
func writePasteboard(_ bytes: UnsafePointer<UInt8>, _ length: Int, _ image: Bool) -> Bool {
    let data = Data(bytes: bytes, count: length)
    if image {
        guard let image = UIImage(data: data) else { return false }
        UIPasteboard.general.image = image
    } else {
        guard let text = String(data: data, encoding: .utf8) else { return false }
        UIPasteboard.general.string = text
    }
    return true
}

private struct ConnectionForm: View {
    @Environment(\.dismiss) private var dismiss
    @State private var endpoint = UserDefaults.standard.string(forKey: "endpoint") ?? ""
    @State private var password = ""
    @State private var error = ""
    @State private var scanning = false
    private let cameraError = "Camera unavailable. Allow camera access or paste a pairing link."

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Daemon URL or pairing link", text: $endpoint)
                        .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                    SecureField("Password (optional)", text: $password)
                } footer: {
                    Text(endpoint.hasPrefix("ws://") ? "Unencrypted connection. Use wss:// outside a trusted network." : "Scan or paste a Paseo pairing link, or enter a WebSocket URL.")
                }
                Section {
                    if DataScannerViewController.isSupported {
                        Button("Scan QR code", systemImage: "qrcode.viewfinder", action: scan)
                    }
                    Button("Connect", action: connect).disabled(endpoint.isEmpty)
                    if !error.isEmpty { Text(error).foregroundStyle(.red) }
                }
            }
            .navigationTitle("Connect to Paseo")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        .sheet(isPresented: $scanning) {
            NavigationStack {
                PairingScanner { result in
                    scanning = false
                    switch result {
                    case .success(let link):
                        endpoint = link
                        error = ""
                    case .failure:
                        error = cameraError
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
    }

    private func scan() {
        Task {
            if AVCaptureDevice.authorizationStatus(for: .video) == .notDetermined {
                _ = await AVCaptureDevice.requestAccess(for: .video)
            }
            guard DataScannerViewController.isAvailable else {
                error = cameraError
                return
            }
            scanning = true
        }
    }

    private func connect() {
        let input = endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        let kind = tpui_ios_connection_kind(input)
        guard kind != 0 else {
            error = "Enter a WebSocket URL or a valid Paseo pairing link"
            return
        }
        if kind == 2 {
            UserDefaults.standard.set(input, forKey: "endpoint")
        }
        tpui_ios_connect(input, password)
        dismiss()
    }
}
