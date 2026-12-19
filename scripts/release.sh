#!/usr/bin/env bash
# Arma la imagen de disco para distribuir: build/Limpia-<versión>.dmg y build/Limpia-<versión>.dmg.sha256
#
# Uso: scripts/release.sh
# La app va firmada ad-hoc y sin notarizar: la primera vez se abre con clic derecho > Abrir.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

./build.sh release
APP="build/release/Limpia.app"
VERSION="$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")"
DMG="build/Limpia-$VERSION.dmg"
codesign --verify --deep --strict "$APP"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG" "$DMG.sha256"
hdiutil create -volname "Limpia" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null

# diskimages-helper a veces retiene un DMG recién creado y verify falla con "Resource temporarily unavailable".
for try in 1 2 3; do
  hdiutil verify "$DMG" >/dev/null 2>&1 && break
  if [ "$try" = 3 ]; then
    echo "error: hdiutil verify falló; si 'hdiutil info' muestra $DMG montado, expúlsalo y vuelve a verificar" >&2
    exit 1
  fi
  sleep 3
done

# Solo el nombre del archivo, para que `shasum -a 256 -c` funcione junto al DMG descargado.
(cd build && shasum -a 256 "Limpia-$VERSION.dmg" > "Limpia-$VERSION.dmg.sha256")
echo "built $DMG ($(du -h "$DMG" | cut -f1))"
