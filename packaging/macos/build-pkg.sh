#!/bin/sh
# Empaqueta TestLock.app + servicio en un .pkg firmado.
# Uso: build-pkg.sh <ruta a TestLock.app> <versión> [identidad "Developer ID Installer: ..."]
set -eu
APP="$1"; VERSION="$2"; IDENTITY="${3:-}"
HERE="$(cd "$(dirname "$0")" && pwd)"
WORK="$(mktemp -d)"
mkdir -p "$WORK/root/Applications" "$WORK/scripts"
cp -R "$APP" "$WORK/root/Applications/"
cp "$HERE/postinstall" "$HERE/preinstall" "$HERE/es.testlock.agent.plist" "$WORK/scripts/"
chmod +x "$WORK/scripts/postinstall" "$WORK/scripts/preinstall"
pkgbuild --root "$WORK/root" --scripts "$WORK/scripts" --identifier es.testlock.student.pkg \
  --version "$VERSION" --install-location / "$WORK/TestLock-unsigned.pkg"
OUT="TestLock-$VERSION.pkg"
if [ -n "$IDENTITY" ]; then
  productsign --sign "$IDENTITY" "$WORK/TestLock-unsigned.pkg" "$OUT"
else
  cp "$WORK/TestLock-unsigned.pkg" "$OUT"
fi
echo "$OUT"
