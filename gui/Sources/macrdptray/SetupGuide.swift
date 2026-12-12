import AppKit
import SwiftUI

/// One page so the user can see which app to drag while either pane is open.
struct SetupGuide: View {
    @ObservedObject var model: SetupModel

    private func t(_ zh: String, _ en: String) -> String { model.text(zh, en) }
    private var steps: Int {
        [model.running, model.snapshot?.screen == true, model.snapshot?.accessibility == true]
            .filter { $0 }.count
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(t("设置远程桌面", "Set up remote desktop"))
                    .font(.system(size: 23, weight: .bold))
                Spacer()
                Text(t("已完成 \(steps) / 3", "\(steps) of 3 complete"))
                    .font(.callout.weight(.medium)).foregroundStyle(.secondary)
            }
            Text(t("你可以随时从菜单栏的显示器图标重新打开此向导。",
                   "Reopen this guide anytime from the display icon in the menu bar."))
                .foregroundStyle(.secondary)
        }
    }

    private var server: some View {
        HStack(spacing: 12) {
            Image(systemName: "desktopcomputer").font(.title2).frame(width: 28)
                .foregroundColor(.accentColor)
            VStack(alignment: .leading, spacing: 4) {
                Text(t("启动 macrdp 服务", "Start the macrdp server")).font(.headline).foregroundStyle(.primary)
                if model.appURL == nil {
                    Text(t("请将 macrdp.app 和控制器放在同一文件夹。",
                           "Keep macrdp.app and the controller in the same folder."))
                } else if model.authBlocked {
                    Text(t("请更新钥匙串中的 Mac 登录密码。", "Update the Mac login password in your Keychain."))
                } else if model.running {
                    Text(t("远程连接使用你的 Mac 账户。", "Remote sign-in uses your Mac account."))
                } else {
                    Text(t("首次启动会将 Mac 登录密码保存在本机钥匙串中。",
                           "First start saves your Mac login password in your Keychain."))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .font(.callout).foregroundStyle(.secondary)
            Spacer(minLength: 6)
            if model.running {
                status(true, active: true)
            } else {
                Button(model.authBlocked ? t("更新密码", "Update Password") : t("启动服务", "Start Server")) {
                    model.start()
                }
                .buttonStyle(.borderedProminent)
                .disabled(model.appURL == nil)
            }
        }
        .padding(.horizontal, 15).padding(.vertical, 14)
        .background(card)
    }

    private var card: some View {
        RoundedRectangle(cornerRadius: 12, style: .continuous)
            .fill(Color(nsColor: .controlBackgroundColor))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(Color(nsColor: .separatorColor), lineWidth: 0.6))
    }

    private var dragHint: some View {
        HStack(spacing: 14) {
            Group {
                if let url = model.appURL {
                    ServerAppDrag(url: url)
                } else {
                    Image(systemName: "questionmark.app.dashed")
                        .font(.largeTitle).foregroundStyle(.secondary)
                }
            }
            .frame(width: 72, height: 72)
            .background(Color.accentColor.opacity(0.06), in: RoundedRectangle(cornerRadius: 14))
            .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(
                Color.accentColor.opacity(0.55), style: StrokeStyle(lineWidth: 1.2, dash: [4, 3])))
            VStack(alignment: .leading, spacing: 5) {
                HStack {
                    Text("macrdp.app").font(.headline)
                    if let url = model.appURL {
                        Button(t("在访达中显示", "Show in Finder")) {
                            NSWorkspace.shared.activateFileViewerSelecting([url])
                        }
                        .buttonStyle(.link).font(.callout)
                    }
                }
                Text(t("依次打开下方两项设置，拖入左侧图标并打开开关。也可以点「＋」添加 macrdp.app。",
                       "Open each pane below. Drag this icon into its list or use + to add macrdp.app, then turn on the switch."))
                    .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(15)
    }

    private func status(_ allowed: Bool?, active: Bool = false) -> some View {
        let color: Color = allowed == true ? .green : (allowed == false ? .orange : .secondary)
        let icon = allowed == true ? "checkmark.circle.fill"
            : (allowed == false ? "exclamationmark.circle.fill" : "circle.dashed")
        let value = allowed == true ? (active ? t("运行中", "Running") : t("已允许", "Allowed"))
            : (allowed == false ? t("待授权", "Needs access") : t("未检查", "Unchecked"))
        return HStack(spacing: 5) {
            Image(systemName: icon).foregroundColor(color)
            Text(value).foregroundStyle(.secondary)
        }.font(.callout.weight(.medium)).fixedSize()
    }

    private func permission(_ action: PermissionAction, _ allowed: Bool?) -> some View {
        let screen = action == .screen
        return HStack(spacing: 12) {
            Image(systemName: screen ? "rectangle.dashed.badge.record" : "accessibility")
                .font(.title2).foregroundColor(.accentColor).frame(width: 28)
            VStack(alignment: .leading, spacing: 4) {
                Text(screen ? t("屏幕录制", "Screen Recording") : t("辅助功能", "Accessibility"))
                    .font(.headline)
                Text(screen ? t("向远程设备显示桌面", "Share the desktop")
                            : t("接收远程键盘和鼠标输入", "Use the remote keyboard and mouse"))
                    .font(.callout).foregroundStyle(.secondary)
            }
            Spacer(minLength: 2)
            if allowed == false {
                Image(systemName: "exclamationmark.circle.fill").foregroundColor(.orange)
                    .accessibilityLabel(t("待授权", "Needs access"))
                Button(t("再次请求", "Ask Again")) { model.request(action) }
                    .buttonStyle(.link).font(.callout)
                    .disabled(!model.canRequest(action))
                    .help(t("由服务端请求这一项权限。系统可能只允许手动开启。",
                            "Ask the server for this permission. macOS may require a manual change."))
            } else {
                status(allowed)
            }
            Button(t("打开设置", "Open Settings")) { model.openPrivacy(action) }
                .accessibilityLabel(screen ? t("打开屏幕录制设置", "Open Screen Recording settings")
                                           : t("打开辅助功能设置", "Open Accessibility settings"))
        }
        .padding(.horizontal, 15).padding(.vertical, 13)
    }

    private var hint: String {
        if let note = model.note { return note }
        if model.waiting { return t("正在等待服务端确认权限…", "Waiting for the server to check access…") }
        if model.needsRestart {
            if !model.granted {
                return t("请确认两项权限都已开启，然后重启一次服务。重启会断开当前连接。",
                         "Turn on both permissions, then restart once. Active clients will disconnect.")
            }
            return t("权限已更改。重启服务后生效，当前远程连接会断开。",
                     "Restart to apply changed permissions. This disconnects active clients.")
        }
        if model.granted {
            return t("权限已就绪。请在连接设置中确认访问地址和网络范围。",
                     "Permissions are ready. Review the address and network access in Connection settings.")
        }
        if model.running && model.snapshot == nil {
            return t("等待服务端报告权限。旧版服务请在系统设置中确认。",
                     "Waiting for a permission report. For older servers, check System Settings.")
        }
        if model.coolingDown {
            return t("若未弹出系统提示，请点「打开设置」手动授权。",
                     "If no prompt appears, use Open Settings to allow access manually.")
        }
        return model.running
            ? t("开启权限后请重新检查。若状态未更新，可手动重启服务。",
                "Recheck after making changes. Restart the server if the status stays the same.")
            : t("启动服务后可检查权限。向导不会自动开启网络访问。",
                "Start the server to check access. Network access stays off by default.")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            header
            server
            VStack(alignment: .leading, spacing: 9) {
                HStack {
                    Text(t("允许 macrdp 访问这台 Mac", "Allow access to this Mac")).font(.headline)
                    Spacer()
                    Button { model.request(.check) } label: {
                        Label(t("重新检查", "Recheck"), systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(.link).disabled(!model.canRequest(.check))
                }
                VStack(spacing: 0) {
                    dragHint
                    Divider()
                    permission(.screen, model.snapshot?.screen)
                    Divider().padding(.leading, 55)
                    permission(.accessibility, model.snapshot?.accessibility)
                }
                .background(card)
                Text(hint).font(.callout).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(minHeight: 34, alignment: .topLeading)
            }
            HStack {
                Button(t("连接设置…", "Connection Settings…")) { model.showConnection() }
                Spacer()
                if model.running && (model.needsRestart || !model.granted) {
                    Button(t("重启服务…", "Restart Server…")) { model.restart() }
                }
                Button(model.granted && !model.needsRestart ? t("完成", "Done") : t("稍后再说", "Later")) {
                    model.controller.setupWindowController?.close()
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(.horizontal, 24).padding(.vertical, 20)
        .frame(width: 560)
        .background(Color(nsColor: .windowBackgroundColor))
    }
}
