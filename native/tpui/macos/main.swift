import AppKit

@MainActor
final class Menus: NSObject {
    @objc func command(_ item: NSMenuItem) {
        if let key = item.keyEquivalent.utf8.first { tpui_menu_key(key) }
    }

    @objc func handleGetURL(
        _ event: NSAppleEventDescriptor,
        withReplyEvent reply: NSAppleEventDescriptor
    ) {
        _ = reply
        guard let raw = event.paramDescriptor(forKeyword: AEKeyword(keyDirectObject))?.stringValue
        else { return }
        raw.withCString { tpui_open_url($0) }
    }

    func install() {
        guard let bar = NSApp.mainMenu else { return }
        func add(_ name: String) -> NSMenu {
            let menu = NSMenu(title: name)
            bar.addItem(withTitle: name, action: nil, keyEquivalent: "").submenu = menu
            return menu
        }
        func shortcut(_ menu: NSMenu, _ name: String, _ key: String) {
            let item = menu.addItem(withTitle: name, action: #selector(command), keyEquivalent: key)
            item.target = self
        }
        let file = add("File")
        shortcut(file, "New Agent", "n")
        shortcut(file, "New Agent in Workspace", "t")
        let view = add("View")
        shortcut(view, "Command Palette", "k")
        shortcut(view, "Find File", "p")
        view.addItem(.separator())
        shortcut(view, "Toggle Sidebar", "b")
        shortcut(view, "Toggle Explorer", "e")
        shortcut(view, "Focus Composer", "l")
        let window = add("Window")
        window.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        window.addItem(withTitle: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        window.addItem(withTitle: "Enter Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f")
            .keyEquivalentModifierMask = [.control, .command]
        NSApp.windowsMenu = window
    }
}

let menus = Menus()
NSAppleEventManager.shared().setEventHandler(
    menus,
    andSelector: #selector(Menus.handleGetURL(_:withReplyEvent:)),
    forEventClass: AEEventClass(kInternetEventClass),
    andEventID: AEEventID(kAEGetURL)
)
let observer = NotificationCenter.default.addObserver(
    forName: NSApplication.didFinishLaunchingNotification, object: nil, queue: .main
) { _ in
    DispatchQueue.main.async { menus.install() }
}
exit(tpui_run())
