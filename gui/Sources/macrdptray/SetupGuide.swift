import AppKit
import SwiftUI

/// One page so the user can see which app to drag while either pane is open.
struct SetupGuide: View {
    @ObservedObject var model: SetupModel

    @ObservedObject var language = AppLanguage.shared
    private var steps: Int {
        [model.running, model.snapshot?.screen == true, model.snapshot?.accessibility == true]
            .filter { $0 }.count
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(L("Set up remote desktop"))
                    .font(.system(size: 23, weight: .bold))
                Spacer(minLength: 6)
                LanguagePicker()
                    .font(.callout)
                Text(L("%@ of 3 complete", String(steps)))
                    .font(.callout.weight(.medium)).foregroundStyle(.secondary)
            }
            Text(L("Reopen this guide anytime from the display icon in the menu bar."))
                .foregroundStyle(.secondary)
        }
    }

    private var server: some View {
        HStack(spacing: 12) {
            Image(systemName: "desktopcomputer").font(.title2).frame(width: 28)
                .foregroundColor(.accentColor)
            VStack(alignment: .leading, spacing: 4) {
                Text(L("Start the macrdp server")).font(.headline).foregroundStyle(.primary)
                if model.appURL == nil {
                    Text(L("Keep macrdp.app and the controller in the same folder."))
                } else if model.authBlocked {
                    Text(L("Update the Mac login password in your Keychain."))
                } else if model.running {
                    Text(L("Remote sign-in uses your Mac account."))
                } else {
                    Text(L("First start saves your Mac login password in your Keychain."))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .font(.callout).foregroundStyle(.secondary)
            Spacer(minLength: 6)
            if model.running {
                status(true, active: true)
            } else {
                Button(model.authBlocked ? L("Update Password") : L("Start Server")) {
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
                    ServerAppDrag(url: url).id(language.choice)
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
                        Button(L("Show in Finder")) {
                            NSWorkspace.shared.activateFileViewerSelecting([url])
                        }
                        .buttonStyle(.link).font(.callout)
                    }
                }
                Text(L("Open each pane below. Drag this icon into its list or use + to add macrdp.app, then turn on the switch."))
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
        let value = allowed == true ? (active ? L("Running") : L("Allowed"))
            : (allowed == false ? L("Needs access") : L("Unchecked"))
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
                Text(screen ? L("Screen Recording") : L("Accessibility"))
                    .font(.headline)
                Text(screen ? L("Share the desktop")
                            : L("Use the remote keyboard and mouse"))
                    .font(.callout).foregroundStyle(.secondary)
            }
            Spacer(minLength: 2)
            if allowed == false {
                Image(systemName: "exclamationmark.circle.fill").foregroundColor(.orange)
                    .accessibilityLabel(L("Needs access"))
                Button(L("Ask Again")) { model.request(action) }
                    .buttonStyle(.link).font(.callout)
                    .disabled(!model.canRequest(action))
                    .help(L("Ask the server for this permission. macOS may require a manual change."))
            } else {
                status(allowed)
            }
            Button(L("Open Settings")) { model.openPrivacy(action) }
                .accessibilityLabel(screen ? L("Open Screen Recording settings")
                                           : L("Open Accessibility settings"))
        }
        .padding(.horizontal, 15).padding(.vertical, 13)
    }

    private var hint: String {
        if let note = model.note { return note }
        if model.waiting { return L("Waiting for the server to check access…") }
        if model.needsRestart {
            if !model.granted {
                return L("Turn on both permissions, then restart once. Active clients will disconnect.")
            }
            return L("Restart to apply changed permissions. This disconnects active clients.")
        }
        if model.granted {
            return L("Permissions are ready. Review the address and network access in Connection settings.")
        }
        if model.running && model.snapshot == nil {
            return L("Waiting for a permission report. For older servers, check System Settings.")
        }
        if model.coolingDown {
            return L("If no prompt appears, use Open Settings to allow access manually.")
        }
        return model.running
            ? L("Recheck after making changes. Restart the server if the status stays the same.")
            : L("Start the server to check access. Network access stays off by default.")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            header
            server
            VStack(alignment: .leading, spacing: 9) {
                HStack {
                    Text(L("Allow access to this Mac")).font(.headline)
                    Spacer()
                    Button { model.request(.check) } label: {
                        Label(L("Recheck"), systemImage: "arrow.clockwise")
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
                Button(L("Connection Settings…")) { model.showConnection() }
                Spacer()
                if model.running && (model.needsRestart || !model.granted) {
                    Button(L("Restart Server…")) { model.restart() }
                }
                Button(model.granted && !model.needsRestart ? L("Done") : L("Later")) {
                    model.controller.setupWindowController?.close()
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(.horizontal, 24).padding(.vertical, 20)
        .frame(width: 560)
        .environment(\.locale, Locale(identifier: language.effective.rawValue))
        .background(Color(nsColor: .windowBackgroundColor))
    }
}
