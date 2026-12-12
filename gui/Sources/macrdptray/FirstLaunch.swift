import AppKit
import SwiftUI

enum FirstLaunch {
    static let shownKey = "didShowFirstLaunchWelcome"

    // RunAtLoad already starts a bootstrapped agent. Never kill the process
    // presenting the first system prompt. Only Restart needs a forced launch.
    static func startArguments(service: String, running: Bool, reloaded: Bool) -> [String] {
        running && !reloaded ? ["kickstart", "-k", service] : ["kickstart", service]
    }

    static func shouldShow(alreadyShown: Bool, agentInstalled: Bool) -> Bool {
        !alreadyShown && !agentInstalled
    }
}

enum SetupText {
    static let chinese = Locale.preferredLanguages.first?.hasPrefix("zh") == true

    static func word(_ zh: String, _ en: String) -> String { chinese ? zh : en }
    static var guide: String { word("开始使用…", "Setup Guide…") }
    static var attention: String { word("检查权限", "Check permissions") }
}

extension AppController {
    func showFirstLaunchWelcomeIfNeeded() {
        let defaults = UserDefaults.standard
        // A stopped but already installed service is also an upgrade.
        let installed = FileManager.default.fileExists(atPath: plistURL.path) || agentState().loaded
        let show = FirstLaunch.shouldShow(
            alreadyShown: defaults.bool(forKey: FirstLaunch.shownKey), agentInstalled: installed)
        if show || installed { defaults.set(true, forKey: FirstLaunch.shownKey) }
        if show { showSetupGuide() }
    }

    @objc func showSetupGuide() {
        if setupWindowController == nil {
            setupWindowController = SetupWindowController(model: setupModel)
        }
        setupWindowController?.show()
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { showSetupGuide() }
        return true
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        if setupWindowController != nil { setupModel.returnedFromSettings() }
    }
}

final class SetupWindowController: NSWindowController, NSWindowDelegate {
    let model: SetupModel

    init(model: SetupModel) {
        self.model = model
        let host = NSHostingController(rootView: SetupGuide(model: model))
        let window = NSWindow(contentViewController: host)
        window.styleMask = [.titled, .closable, .miniaturizable]
        window.title = SetupText.word("开始使用 macrdp", "Set up macrdp")
        window.isReleasedWhenClosed = false
        window.setContentSize(host.view.fittingSize)
        window.center()
        super.init(window: window)
        window.delegate = self
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not supported") }

    func show() {
        model.request(.check)
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    // Leave the drag source exposed beside System Settings, including on
    // laptops where an app opened in the middle can cover the entire guide.
    func leaveIconVisible() {
        guard let window, let frame = window.screen?.visibleFrame else { return }
        window.setFrameOrigin(NSPoint(x: frame.minX + 12, y: window.frame.minY))
    }

    func windowWillClose(_ notification: Notification) {
        model.awaitingSettings = false
        let app = model.controller
        app.setupWindowController = nil
        if app.settingsWindowController == nil { NSApp.setActivationPolicy(.accessory) }
    }
}

/// The guide and Advanced share one request queue. The helper never calls
/// capture or Accessibility APIs. Only the active LaunchAgent knows its grants.
final class SetupModel: ObservableObject {
    unowned let controller: AppController
    let store: PermissionStore
    let chinese: Bool
    @Published var appURL: URL?
    @Published var pid: Int?
    @Published var authBlocked = false
    @Published var snapshot: PermissionSnapshot?
    @Published var note: String?
    @Published private(set) var waiting = false
    @Published private(set) var coolingDown = false
    var awaitingSettings = false
    private var pendingID: String?
    private var pendingPID: Int?
    private var deadline = Date.distantPast

    init(controller: AppController, chinese: Bool = SetupText.chinese) {
        self.controller = controller
        self.store = PermissionStore(directory: controller.configURL.deletingLastPathComponent())
        self.chinese = chinese
    }

    var running: Bool { pid != nil && !authBlocked }
    var granted: Bool { snapshot?.screen == true && snapshot?.accessibility == true }
    var needsRestart: Bool { snapshot?.restartNeeded == true }

    func text(_ zh: String, _ en: String) -> String { chinese ? zh : en }

    func refresh() { refresh(pid: controller.agentState().pid) }

    func refresh(pid newPID: Int?) {
        if pid != newPID {
            note = nil
            waiting = false
            pendingID = nil
            pid = newPID
        }
        let blocked = newPID != nil && controller.authStatus() != nil
        if blocked != authBlocked { authBlocked = blocked }
        let found = controller.locateServerApp()
        if appURL != found { appURL = found }
        let status = store.read(pid: newPID)
        if snapshot != status { snapshot = status }
        if waiting, pendingPID == newPID, let pendingID, status?.requestID == pendingID {
            self.pendingID = nil
            waiting = false
            note = nil
        }
    }

    func canRequest(_ action: PermissionAction) -> Bool {
        guard running, let snapshot, snapshot.pid == pid, !waiting else { return false }
        switch action {
        case .check: return true
        case .screen: return !coolingDown && !snapshot.screen
        case .accessibility: return !coolingDown && !snapshot.accessibility
        }
    }

    func request(_ action: PermissionAction) {
        refresh()
        guard canRequest(action) else { return }
        do {
            pendingID = try store.request(action, pid: pid)
            pendingPID = pid
            if action != .check { awaitingSettings = true }
            waiting = true
            note = nil
            deadline = Date().addingTimeInterval(8)
            if action != .check {
                coolingDown = true
                DispatchQueue.main.asyncAfter(deadline: .now() + 5.5) { [weak self] in
                    self?.coolingDown = false
                }
            }
            poll()
        } catch {
            note = text("无法请求服务端检查，请确认服务已启动。", "Check that the server is running and try again.")
        }
    }

    private func poll() {
        let id = pendingID
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.55) { [weak self] in
            guard let self, self.waiting, self.pendingID == id else { return }
            self.refresh()
            guard self.waiting else { return }
            if Date() < self.deadline {
                self.poll()
            } else {
                self.waiting = false
                self.pendingID = nil
                self.note = self.text("服务端还未响应。请检查系统提示，稍后再试。",
                                      "Still waiting for the server. Check for a macOS prompt and try again.")
            }
        }
    }

    func openPrivacy(_ action: PermissionAction) {
        awaitingSettings = true
        controller.setupWindowController?.leaveIconVisible()
        if action == .screen { controller.openScreenRecording() }
        if action == .accessibility { controller.openAccessibility() }
    }

    func returnedFromSettings() {
        guard awaitingSettings else { return }
        awaitingSettings = false
        if !waiting { request(.check) }
    }

    func start() {
        refresh()
        if authBlocked { controller.fixPassword() }
        else if pid == nil { controller.start() }
        refreshAfterStart()
    }

    func restart() {
        refresh()
        guard running, needsRestart || !granted else { return }
        let alert = NSAlert()
        alert.messageText = text("重启 macrdp 服务？", "Restart macrdp?")
        alert.informativeText = text("当前远程连接会断开。请确保你能在这台 Mac 上完成设置。",
                                     "Active clients will disconnect. Make sure you can finish setup on this Mac.")
        alert.addButton(withTitle: text("取消", "Cancel"))
        alert.addButton(withTitle: text("重启服务", "Restart Server"))
        guard alert.runModal() == .alertSecondButtonReturn else { return }
        controller.applyIfRunning()
        refreshAfterStart()
    }

    private func refreshAfterStart() {
        refresh()
        for delay in [1.0, 3.0] {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in self?.refresh() }
        }
    }

    func showConnection() {
        controller.showSettings()
        controller.settingsWindowController?.model.section = .connection
    }
}
