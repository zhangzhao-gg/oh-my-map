#!/bin/bash
# [INPUT]: Rust 工具链与 macOS 签名工具
# [OUTPUT]: target/preview.noindex/oh-my-map.app
# [POS]: 本机预览打包，无 MOD 文件，不安装到系统
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --locked
dir="${CARGO_TARGET_DIR:-target}"
app="$dir/preview.noindex/oh-my-map.app"
mkdir -p "$app/Contents/MacOS"
cp "$dir/release/oh-my-map" "$app/Contents/MacOS/oh-my-map"
version=$("$dir/release/oh-my-map" --version | cut -d' ' -f2)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.okethan.oh-my-map</string>
<key>CFBundleName</key><string>oh-my-map</string>
<key>CFBundleExecutable</key><string>oh-my-map</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
echo "$app"
