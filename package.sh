# Build packages for the person's own computer(s):
#   ./package.sh            -> Linux .deb
#   ./package.sh --win      -> Windows portable .zip (needs `zig` on PATH for cargo-zigbuild)
#   ./package.sh --mac      -> macOS .app .zip (binary must be built on the Mac first,
#                              e.g. `cargo build --release` there; or pass --mac <dir>)
# Output goes to ../packages/. Only reads app/, writes outside it needs approval.
set -euo pipefail
cd "$(dirname "$0")"
SRCDIR=$(pwd)
VERSION=$(grep -m1 '^version' Cargo.toml | sed 's/[^0-9.]//g')
NAME="k86-config"
OUT="../packages"
mkdir -p "$OUT"

echo "==> building release binary"
cargo build --release

if [ "${1:-}" = "--win" ]; then
  STAGE="${TMPDIR:-/tmp}/k86-pack-$$"
  mkdir -p "$STAGE"
  echo "==> building Windows exe (cargo-zigbuild)"
  rustup target add x86_64-pc-windows-gnu
  cargo zigbuild --release --target x86_64-pc-windows-gnu
  mkdir "$STAGE/$NAME"
  cp "target/x86_64-pc-windows-gnu/release/$NAME.exe" "$STAGE/$NAME/"
  cp assets/70-k86-keyboard.rules "$STAGE/$NAME/" 2>/dev/null || true
  cat > "$STAGE/$NAME/INSTALL.txt" <<'EOF'
Configurador K86 (k86-config) - Windows
1. Unzip anywhere (for example C:\k86-config).
2. Double-click k86-config.exe.
3. Plug the keyboard in with a cable, or pair it by Bluetooth and connect
   from inside the app ("Dispositivo" tab). No driver installation needed;
   Windows uses its built-in HID driver.
The app is self-contained: no other files are required.
EOF
  (cd "$STAGE" && zip -qr "$SRCDIR/$OUT/$NAME-$VERSION-windows-x64.zip" "$NAME")
  echo "==> done: $OUT/$NAME-$VERSION-windows-x64.zip"
elif [ "${1:-}" = "--mac" ]; then
  # Run this on the Mac itself: build there, then pack.
  BIN="${2:-target/release/$NAME}"
  [ -f "$BIN" ] || { echo "binário não encontrado: $BIN (compile no Mac com: cargo build --release)"; exit 1; }
  file "$BIN" | grep -q Mach-O || echo "avis: $BIN não parece um Mach-O"
  STAGE="${TMPDIR:-/tmp}/k86-pack-mac-$$"
  rm -rf "$STAGE"
  APP="$STAGE/$NAME.app/Contents"
  mkdir -p "$APP/MacOS" "$APP/Resources" "$STAGE/$NAME"
  cp "$BIN" "$APP/MacOS/$NAME"
  chmod +x "$APP/MacOS/$NAME"
  cat > "$APP/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>Configurador K86</string>
  <key>CFBundleIdentifier</key><string>local.$NAME</string>
  <key>CFBundleExecutable</key><string>$NAME</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
  cat > "$STAGE/$NAME/README-MACOS.txt" <<'EOF'
Configurador K86 (k86-config) - macOS
1. Arraste "k86-config.app" para a pasta Aplicativos (opcional).
2. Dê dois cliques nele. Se o macOS dizer que o app não foi verificado:
   botão direito (ou Controle-clique) no app -> Abrir -> Abrir de novo.
3. Conecte o teclado pelo cabo, ou pareie por Bluetooth e conecte
   dentro do app (aba "Dispositivo"). Não precisa instalar driver.
EOF
  # keep the zip inside the project; the staging folder can live anywhere
  (cd "$STAGE" && zip -qry "$SRCDIR/$OUT/$NAME-$VERSION-macos.zip" "$NAME.app" "$NAME")
  rm -rf "$STAGE"
  echo "==> done: $OUT/$NAME-$VERSION-macos.zip (não assinado; no Mac: botão direito -> Abrir)"
else
  echo "==> assembling .deb"
  STAGE="${TMPDIR:-/tmp}/k86-pack-$$"
  mkdir -p "$STAGE/DEBIAN" "$STAGE/usr/bin" "$STAGE/usr/share/applications" \
           "$STAGE/usr/share/pixmaps" "$STAGE/lib/udev/rules.d"
  cp target/release/$NAME "$STAGE/usr/bin/$NAME"
  cp assets/70-k86-keyboard.rules "$STAGE/lib/udev/rules.d/70-k86-keyboard.rules"
  cp ../app/icon.png "$STAGE/usr/share/pixmaps/k86-config.png" 2>/dev/null || true
  cat > "$STAGE/usr/share/applications/k86-config.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Configurador K86
Comment=Configure the K86 keyboard (keys, lights, macros, screen)
Exec=/usr/bin/k86-config
Icon=k86-config
Terminal=false
Categories=Utility;HardwareSettings;
EOF
  cat > "$STAGE/DEBIAN/control" <<EOF
Package: k86-config
Version: $VERSION
Section: utils
Priority: optional
Architecture: amd64
Depends: libgtk-3-0 | libgtk-4-1, libudev1
Maintainer: local build <local@localhost>
Description: Configurator for the K86 keyboard
 Own configurator for the K86 (wired and Bluetooth):
 key remapping, per-key lighting, macros, three profiles, screen
 images and live effects. Includes a udev rule so ordinary users
 can reach the keyboard over Bluetooth.
EOF
  dpkg-deb --build --root-owner-group "$STAGE" "$OUT/$NAME-$VERSION-amd64.deb"
  echo "==> done: $OUT/$NAME-$VERSION-amd64.deb"
fi