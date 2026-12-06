#!/usr/bin/env bash
# Package the already-built binary. Usage: package-macos.sh <binary> <asset-directory>
set -euo pipefail

binary=${1:?Pass the native Studio executable}
output=${2:?Pass the release asset directory}
version=$("$binary" --version | awk '{print $NF}')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
arch=$(lipo -archs "$binary")
case "$arch" in arm64|x86_64) ;; *) echo "Unexpected architecture: $arch" >&2; exit 1 ;; esac

temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
app="$temp/Open Pocket Studio.app"
mkdir -p "$app/Contents/MacOS" "$output"
install -m 755 "$binary" "$app/Contents/MacOS/open-pocket-studio"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>open-pocket-studio</string>
  <key>CFBundleIdentifier</key><string>io.github.lakomoor.open-pocket-studio</string>
  <key>CFBundleName</key><string>Open Pocket Studio</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
"$app/Contents/MacOS/open-pocket-studio" --version

asset="$output/OpenPocketStudio-native-$version-macos-$arch.zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$asset"
unzip -tq "$asset"
