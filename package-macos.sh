#!/bin/bash
# [INPUT]: Rust 工具链、app-icon.svg、macOS 图标与签名工具
# [OUTPUT]: target/preview.noindex/<版本>/oh-my-map.app
# [POS]: 本机预览打包，无 MOD 文件，不安装到系统
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --locked
dir="${CARGO_TARGET_DIR:-target}"
version=$("$dir/release/oh-my-map" --version | cut -d' ' -f2)
app="$dir/preview.noindex/$version/oh-my-map.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$dir/release/oh-my-map" "$app/Contents/MacOS/oh-my-map"

# ---- 生成标准图标集，避免将派生位图提交到仓库 ----
work=$(mktemp -d "$dir/icon.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
icons="$work/map.iconset"
mkdir "$icons"
sips -s format png app-icon.svg --out "$work/map.png" >/dev/null
for px in 16 32 128 256 512; do
    name="$icons/icon_${px}x${px}"
    sips -Z "$px" "$work/map.png" --out "$name.png" >/dev/null
    sips -Z "$((2 * px))" "$work/map.png" --out "$name@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/map.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.okethan.oh-my-map</string>
<key>CFBundleName</key><string>oh-my-map</string>
<key>CFBundleIconFile</key><string>map.icns</string>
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
