#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
if [[ $(uname) != Darwin ]]; then
    echo "Build on macOS with Xcode and stable Rust." >&2
    exit 1
fi
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --release -p agentix
app="$PWD/target/Agentix.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" target/Agentix.iconset
install -m 644 crates/app/brands/LobeHub-LICENSE.txt "$app/Contents/Resources/LobeHub-LICENSE.txt"
install -m 644 crates/app/workbench/LICENSES.txt "$app/Contents/Resources/LICENSES.txt"
install -m 755 target/release/agentix "$app/Contents/MacOS/agentix"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        suffix=""
        if [[ $scale == 2 ]]; then suffix="@2x"; fi
        pixels=$((size * scale))
        sips -z "$pixels" "$pixels" crates/app/assets/agentix.png \
            --out "target/Agentix.iconset/icon_${size}x${size}${suffix}.png" >/dev/null
    done
done
iconutil -c icns target/Agentix.iconset -o "$app/Contents/Resources/Agentix.icns"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Agentix</string>
<key>CFBundleExecutable</key><string>agentix</string>
<key>CFBundleIconFile</key><string>Agentix.icns</string>
<key>CFBundleIdentifier</key><string>com.mvriu5.agentix</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" target/Agentix-macOS.zip
echo "Built $app"
