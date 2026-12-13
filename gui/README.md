# macrdp Controller (menu-bar app)

A small AppKit menu-bar (tray) app that **controls** the macrdp LaunchAgent and
its `config.env` — start/stop the server, flip feature toggles, jump to the
permission panes, and open the log. It's a separate controller process, not the
server: quitting it leaves macrdp running under launchd.

## Why a separate process (not UI inside the Rust binary)

macrdp's tokio runtime owns the main thread, but AppKit's menu bar **must** run
on the main thread — so an in-process UI would mean restructuring the carefully
tuned threading/QoS model. The controller sidesteps that entirely: it drives
the server through `launchctl` and the shared `config.env`. TCC is unaffected —
the Screen Recording / Accessibility grants belong to the macrdp *binary* (the
API caller), and this controller needs none of them.

## Build & install

Prereq: build the server bundle (`../packaging/make-app.sh`). You do **not**
need to run `install-launchagent.sh` — the controller **self-installs** the
LaunchAgent and onboards the Keychain password on first **Start** (see below).

```bash
./make-tray-app.sh                                  # -> /Applications/macrdpController.app
APP_DIR="$HOME/Applications" ./make-tray-app.sh     # or install without sudo
open "/Applications/macrdpController.app"            # display icon appears in the menu bar
```

Built with plain SwiftPM (no `.xcodeproj`): `swift build -c release` produces
the executable, `make-tray-app.sh` wraps it into a signed `LSUIElement` bundle
in `target/` and installs it.

The bundle-ID prefix is configurable with `BUNDLE_PREFIX` (default `com.clintcan`)
— the controller becomes `$BUNDLE_PREFIX.macrdp.controller` and derives the
server's LaunchAgent label by stripping `.controller` at runtime. **Use the same
`BUNDLE_PREFIX` here as in `../packaging/`**, or the controller drives the wrong
agent.

## Language and appearance

The globe menu in the guide, settings sidebar and status menu switches between
the system preference, English, Simplified Chinese, Traditional Chinese and
Japanese. `interfaceLanguage` is a controller preference. Changes update open
windows and menus and leave the server configuration, keyboard layout and
active sessions alone. The server reads the selection when it needs to send
the local unlock notification. macOS controls the language of system prompts.

The menu discovers bundled languages. See [Contributing translations](../docs/translations.md)
for controller strings, notifications, usage descriptions and coverage checks.

The guide, drag preview, About window and running controller's Dock icon use
the stock artwork with an appearance-specific plate. With Xcode 26 or later,
both bundles also include the corresponding light
and dark Icon Composer assets for Finder. Earlier toolchains retain the
legacy .icns. Custom icons bypass this rendering. The drag always supplies the real
server application's file URL.

## Preview setup guide

Copy both preview apps to `/Applications` and open **macrdpController**.
The guide opens on first use or when permissions are missing. With both grants, opening the controller shows Connection settings. Disable automatic reminders in the guide or Advanced → Permissions. To reopen it after an upgrade
or after choosing **Later**, choose **Setup Guide…** from the display icon in
the menu bar. Click **Start Server** for the initial setup.

1. The controller looks for `macrdp.app` beside itself, then in `/Applications`
   and `~/Applications`.
2. It asks for your Mac account password if needed. Both apps use `security` to
   access the same Keychain entry.
3. It writes and loads the LaunchAgent pointing at that server bundle.

Use **Open Settings** for Screen Recording and Accessibility. Drag the guide's
**macrdp.app** icon into each list or use **+**, then enable the server.
**Recheck** asks the server to run its own signed executable in passive
`--permission-probe` mode. It calls the screen and accessibility preflight
APIs and exits before initializing the listener, Keychain or capture.
A grant seen only by a new process appears as **Allowed, restart required**.
While the controller runs it rechecks grants, even if reminders are disabled.
If a restart is needed after both grants are confirmed, the controller sends a separate
PID-bound apply request. The server rechecks access and waits for an idle desktop,
including the reconnect grace, pending lock and physical screen restoration.
A suspected text-only capture denial can instead be retried once on the next connection. A stopped agent stays stopped. **Ask Again** requests
one missing permission and opens the corresponding System Settings pane
even after macOS stops showing its consent dialog. **Restart Server…**
disconnects active clients. An ad-hoc rebuild may need fresh grants.

Automatic restart requires PID 1 as the parent and an `XPC_SERVICE_NAME` matching
the server's bundle identifier, including any custom `BUNDLE_PREFIX`. A process
orphaned by a terminal can also have PID 1 as its parent. Without a matching
label, restart the server manually after granting access.

The server writes `permission-status.json` in `~/Library/Application Support/macrdp/`.
The controller checks the active LaunchAgent PID and process start time before
using a report or sending a request via `permission-request.json`. At startup,
the server requests at most one missing permission, with a 24-hour interval
per permission across restarts. Manual requests have a five-second cooldown per permission. This never blocks opening Settings.

No Terminal, no `install-launchagent.sh`. For unattended/MDM deploys there's a
headless equivalent:

```bash
macrdpController.app/Contents/MacOS/macrdptray --install-agent   # locate + write + load agent
macrdpController.app/Contents/MacOS/macrdptray --print-paths      # diagnose resolved paths (no side effects)
```
(`--install-agent` assumes the Keychain password is set separately.)

## Menu

- **Status header** — running (with pid) / stopped / not installed; a
  **⚠️ error** line appears when stopped and the log shows a known failure (login
  failed / port in use / crash). The menu-bar icon dims when not running.
- **Set Up Remote Desktop** — one click applies the recommended config (virtual
  display + detach + H.264 + app-switcher HUD + per-connection workers) and
  starts. Shown until that config is active.
- **Start · Stop · Restart** — self-installs on first run, then `kickstart -k` /
  `bootout` the agent (with EIO retry).
- **Options** — H.264 / AAC / HiDPI / **Un-minimize on Cmd+Tab** / **App-switcher HUD** /
  **Per-connection workers (reconnect fix)** checkmarks, **Drive / Smart-card
  redirection** toggles, **UDP multitransport** + **↳ Move video to UDP (clean
  link only)** (experimental; mutually exclusive with per-connection workers,
  enforced with an alert), plus **Allow network connections** (flips `BIND` between
  `127.0.0.1` and `0.0.0.0`, preserving the port, with a confirmation before
  exposing to the LAN); shows the current listening address. All write
  `config.env` and live-`kickstart` if running.
- **Install smart-card handler…** — one-time privileged install of the PC/SC IFD
  handler (the redirection toggle only flips the server flag). Pops up a list of
  your **attached USB devices** to pick the load trigger (macOS loads the driver
  only on a USB hotplug matching its VID/PID), passes the choice to the embedded
  installer as `IFD_VID`/`IFD_PID`, and runs it (one admin prompt). Choose
  *Keep default trigger* to leave the bundle's baked-in IDs.
- **Display** — **Virtual display (headless)** toggle, a **Primary screen** radio
  (`PRIMARY_MODE`: *Keep local screen on* / *Detach — move apps to remote* /
  *Blank — keep apps on Mac*), and a **Virtual display resolution** picker
  (1280×720 / 1600×900 / 1920×1080 default / 2560×1440). **Detach** disables the
  physical panel so macOS moves your real apps onto the virtual display (the
  responsive "remote into my desktop" setup); **Blank** (capture) just blacks the
  panel and leaves apps on it. Both need the virtual display, so picking either
  auto-enables it; turning the virtual display off resets the mode to *Keep on*.
  A virtual display at the client's resolution is captured 1:1 (no scaling), so
  it's snappier than mirroring a non-matching panel.
- **Edit config… · Set/Change Account Password…** — edit flags; (re)store the
  Keychain password.
- **Open Logs** — opens `~/Library/Logs/macrdp.log`.
- **Setup Guide…** reopens the [preview setup guide](#preview-setup-guide).
  **Advanced › Permissions** shows the same server report and offers **Refresh status**.
- **Quit Controller** — quits the menu-bar app only; the server keeps running.

## Distribution (paid product)

Ad-hoc signing is local-only. For a shippable build, sign with a Developer ID
and notarize (same env contract as `packaging/`):

```bash
xcrun notarytool store-credentials macrdp-notary \
  --apple-id you@example.com --team-id TEAMID --password <app-specific-pw>

CODESIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
  NOTARIZE=1 NOTARY_PROFILE=macrdp-notary ./make-tray-app.sh
```

This is MIT-licensed; selling a productized, notarized build + support is fully
compatible with that (you're selling the product, not a license exemption).
The Mac App Store is not viable for the server it controls (private
`CGVirtualDisplay` API + system-wide input/capture) — ship a direct download.

## Notes
- To auto-launch the controller at login: System Settings → General →
  Login Items → add `macrdpController.app` (the server itself already
  autostarts via its own LaunchAgent).
