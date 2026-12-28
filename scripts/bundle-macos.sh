#!/bin/sh
# Builds target/Cuecard.app, with the `cuecard` command inside it.
set -eu
cd "$(dirname "$0")/.."

cargo build --release --workspace --locked
app=target/Cuecard.app
version=$(cargo pkgid -p cuecard-gui | sed 's/.*[@#]//')
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/cuecard target/release/cuecard-gui "$app/Contents/MacOS/"
cp assets/icon.icns "$app/Contents/Resources/"
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>cuecard-gui</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundleIdentifier</key><string>io.github.hongyilyu.cuecard</string>
  <key>CFBundleName</key><string>Cuecard</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$app"
echo "Built $app"
