#!/bin/bash
# Compila y arma la app: ./build.sh [release|debug]
set -euo pipefail
cd "$(dirname "$0")"
config="${1:-release}"
app="build/$config/Limpia.app"
# La versión sale de Cargo.toml: es la única fuente.
version=$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)
: "${version:?no se encontró la versión en Cargo.toml}"

if [ "$config" = release ]; then cargo build --release; else cargo build; fi
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/$config/limpia" "$app/Contents/MacOS/Limpia"

# En CI no se regenera: tras un checkout las fechas son arbitrarias y el .icns del repo ya está al día.
if [ ! -f assets/Limpia.icns ] || { [ -z "${CI:-}" ] && [ assets/icon.svg -nt assets/Limpia.icns ]; }; then
    set=$(mktemp -d)/Limpia.iconset
    mkdir "$set"
    for side in 16 32 128 256 512; do
        sips -s format png -z $side $side assets/icon.svg --out "$set/icon_${side}x${side}.png" >/dev/null
        sips -s format png -z $((side * 2)) $((side * 2)) assets/icon.svg --out "$set/icon_${side}x${side}@2x.png" >/dev/null
    done
    iconutil -c icns "$set" -o assets/Limpia.icns
fi
cp assets/Limpia.icns "$app/Contents/Resources/"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>dev.onilabs.limpia</string>
    <key>CFBundleName</key><string>Limpia</string>
    <key>CFBundleExecutable</key><string>Limpia</string>
    <key>CFBundleIconFile</key><string>Limpia</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleDevelopmentRegion</key><string>es</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSDesktopFolderUsageDescription</key><string>Para medir cuánto ocupa tu Escritorio.</string>
    <key>NSDocumentsFolderUsageDescription</key><string>Para medir cuánto ocupan tus Documentos.</string>
    <key>NSDownloadsFolderUsageDescription</key><string>Para medir tus Descargas y encontrar instaladores que ya usaste.</string>
    <key>NSRemovableVolumesUsageDescription</key><string>Para medir los discos que conectes.</string>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "$PWD/$app"
