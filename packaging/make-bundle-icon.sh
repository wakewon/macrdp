#!/bin/bash
# Stage the signed bundle's Finder and runtime icons. Never rewrite an installed app.
set -euo pipefail

package="$(cd "$(dirname "$0")" && pwd)"
contents="$1/Contents"
source_png="$2"
resources="$contents/Resources"
plist="$contents/Info.plist"
echo "==> app icon: $(basename "$source_png")"
"$package/make-icns.sh" "$source_png" "$resources/AppIcon.icns"
/usr/bin/plutil -replace CFBundleIconFile -string AppIcon "$plist"

# Private/custom icons keep their own appearance and bypass our drawing code.
if [[ "$source_png" != "$package/icon.png" ]]; then exit 0; fi
cp "$source_png" "$resources/macrdp-icon.png"

# Icon Composer support starts with Xcode 26. Keep the legacy .icns and the
# in-app renderer available on machines with Command Line Tools only.
if [[ -n "${ICON_DEVELOPER_DIR:-}" ]]; then export DEVELOPER_DIR="$ICON_DEVELOPER_DIR"; fi
xcode="$(xcodebuild -version 2>/dev/null | awk '/^Xcode / {print int($2)}' || true)"
if [[ -z "$xcode" || "$xcode" -lt 26 ]]; then
    echo "==> older toolchain, using AppIcon.icns"
    exit 0
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/AppIcon.icon" "$work/compiled"
cp "$package/app-icon.json" "$work/AppIcon.icon/icon.json"
xcrun --sdk macosx swiftc -parse-as-library \
    "$package/../gui/Sources/macrdptray/AdaptiveAppIcon.swift" "$package/ExportIcons.swift" \
    -o "$work/export-icons"
"$work/export-icons" "$source_png" "$work/AppIcon.icon/Assets"
minimum="$(/usr/bin/plutil -extract LSMinimumSystemVersion raw -o - "$plist")"
xcrun actool --platform macosx --target-device mac --minimum-deployment-target "$minimum" \
    --app-icon AppIcon --output-partial-info-plist "$work/icon.plist" \
    --compile "$work/compiled" "$work/AppIcon.icon"
test -s "$work/compiled/Assets.car"
cp "$work/compiled/Assets.car" "$resources/Assets.car"
/usr/bin/plutil -replace CFBundleIconName -string AppIcon "$plist"
echo "==> staged the default and dark Icon Composer variants"
