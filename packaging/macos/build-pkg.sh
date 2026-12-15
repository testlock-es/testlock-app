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
  --version "$VERSION" --install-location / "$WORK/TestLock-component.pkg"

# Instalador con la imagen de la marca y una bienvenida en español.
mkdir -p "$WORK/resources"
cp "$HERE/background.png" "$HERE/background-dark.png" "$HERE/welcome.html" "$WORK/resources/"
cat > "$WORK/distribution.xml" <<EOF
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="2">
  <title>TestLock</title>
  <welcome file="welcome.html" mime-type="text/html"/>
  <background file="background.png" mime-type="image/png" alignment="bottomleft" scaling="proportional"/>
  <background-darkAqua file="background-dark.png" mime-type="image/png" alignment="bottomleft" scaling="proportional"/>
  <options customize="never" require-scripts="false" hostArchitectures="arm64,x86_64"/>
  <domains enable_localSystem="true"/>
  <choices-outline>
    <line choice="es.testlock.student.pkg"/>
  </choices-outline>
  <choice id="es.testlock.student.pkg" visible="false" title="TestLock">
    <pkg-ref id="es.testlock.student.pkg"/>
  </choice>
  <pkg-ref id="es.testlock.student.pkg" version="$VERSION" onConclusion="none">TestLock-component.pkg</pkg-ref>
</installer-gui-script>
EOF
productbuild --distribution "$WORK/distribution.xml" --resources "$WORK/resources" --package-path "$WORK" "$WORK/TestLock-unsigned.pkg"
OUT="TestLock-$VERSION.pkg"
if [ -n "$IDENTITY" ]; then
  productsign --sign "$IDENTITY" "$WORK/TestLock-unsigned.pkg" "$OUT"
else
  cp "$WORK/TestLock-unsigned.pkg" "$OUT"
fi
echo "$OUT"
