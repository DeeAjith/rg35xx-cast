#!/bin/sh
# Builds into dist/: the console part, and the viewer for Mac (installer), Windows (one .exe), Linux (x86_64, aarch64) and Android TV (.apk).
# "./build.sh console|windows|linux|tv|mac" builds one part. Runs on a Mac; needs rustup, uv, pkg-config (Linux), JDK and Android SDK 34 (TV).
set -e; cd "$(dirname "$0")"; mkdir -p dist; V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml); T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }; ONLY=$1
export RUSTFLAGS="--remap-path-prefix=$HOME=/build" # no home folder names inside the apps
python3 notices.py > "$T/THIRD-PARTY.txt" 2>/dev/null
zig() { uvx -q --from cargo-zigbuild --with ziglang "$@"; }

if want console; then
  zig cargo-zigbuild zigbuild --release --no-default-features --bin rgcast-send --target aarch64-unknown-linux-gnu.2.31
  mkdir "$T/rg35xx-cast-console"; cp console/* target/aarch64-unknown-linux-gnu/release/rgcast-send LICENSE "$T/THIRD-PARTY.txt" "$T/rg35xx-cast-console/"; rm "$T/rg35xx-cast-console/wifistable"
  COPYFILE_DISABLE=1 tar --no-xattrs -C "$T" -czf dist/rg35xx-cast-console.tar.gz rg35xx-cast-console
fi

if want windows; then
  sips -z 256 256 -s format ico mac/icon.png --out "$T/icon.ico" >/dev/null
  echo '1 ICON "icon.ico"' > "$T/app.rc"; (cd "$T"; uvx -q --from ziglang python-zig rc /:auto-includes none app.rc app.res)
  RUSTFLAGS="$RUSTFLAGS -C link-arg=$T/app.res" zig cargo-zigbuild zigbuild --release --bin rgcast-view --target x86_64-pc-windows-gnu
  cp target/x86_64-pc-windows-gnu/release/rgcast-view.exe dist/rg35xx-cast-windows.exe
fi

if want linux; then
  for a in amd64:x86_64 arm64:aarch64; do
    d=${a%:*}; r=${a#*:}; mkdir -p "$T/$d" "$T/rg35xx-cast"
    for p in libasound2 libasound2-dev; do # only linked against, the user's own copy is used
      curl -fsS "https://deb.debian.org/debian/pool/main/a/alsa-lib/${p}_1.2.4-1.1_$d.deb" -o "$T/p.deb"; tar -xOf "$T/p.deb" data.tar.xz | tar -xJ -C "$T/$d"
    done
    PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR="$T/$d" PKG_CONFIG_LIBDIR="$T/$d/usr/lib/$r-linux-gnu/pkgconfig" \
      zig cargo-zigbuild zigbuild --release --bin rgcast-view --target $r-unknown-linux-gnu.2.31
    cp target/$r-unknown-linux-gnu/release/rgcast-view "$T/rg35xx-cast/rg35xx-cast"; cp LICENSE "$T/THIRD-PARTY.txt" "$T/rg35xx-cast/"
    COPYFILE_DISABLE=1 tar --no-xattrs -C "$T" -czf "dist/rg35xx-cast-linux-$r.tar.gz" rg35xx-cast
  done
fi

if want tv; then tv/build.sh >/dev/null; cp "tv/RG35XX Cast.apk" dist/rg35xx-cast-androidtv.apk; fi

want mac || exit 0
for r in aarch64 x86_64; do MACOSX_DEPLOYMENT_TARGET=13.0 cargo build -q --release --bin rgcast-view --target $r-apple-darwin; done
rm -rf "RG35XX Cast.app"; A="RG35XX Cast.app/Contents"; mkdir -p "$A/MacOS" "$A/Resources" "$T/i.iconset"; lipo -create -output "$A/MacOS/rgcast-view" target/*-apple-darwin/release/rgcast-view; cp LICENSE "$T/THIRD-PARTY.txt" "$A/Resources/"
for s in 16 32 128 256 512; do
  sips -z $s $s mac/icon.png --out "$T/i.iconset/icon_${s}x$s.png" >/dev/null; d=$((s * 2)); sips -z $d $d mac/icon.png --out "$T/i.iconset/icon_${s}x$s@2x.png" >/dev/null
done
iconutil -c icns -o "$A/Resources/icon.icns" "$T/i.iconset"
cat > "$A/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleName</key><string>RG35XX Cast</string><key>CFBundleDisplayName</key><string>RG35XX Cast</string><key>CFBundleIdentifier</key><string>local.rg35xx.cast</string><key>CFBundleExecutable</key><string>rgcast-view</string><key>CFBundleIconFile</key><string>icon</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>$V</string><key>CFBundleVersion</key><string>$V</string><key>LSApplicationCategoryType</key><string>public.app-category.games</string><key>NSHighResolutionCapable</key><true/><key>LSMinimumSystemVersion</key><string>13.0</string><key>NSLocalNetworkUsageDescription</key><string>Finds your console on this Wi-Fi and shows its screen.</string></dict></plist>
P
xattr -cr "RG35XX Cast.app"; codesign -s - -f "RG35XX Cast.app" 2>/dev/null; codesign --verify --strict "RG35XX Cast.app"
mkdir "$T/d"; cp -R "RG35XX Cast.app" "$T/d/"; ln -s /Applications "$T/d/Applications"
hdiutil create -quiet -ov -fs HFS+ -format UDZO -volname "RG35XX Cast" -srcfolder "$T/d" dist/rg35xx-cast-mac.dmg
echo "built RG35XX Cast.app and dist/rg35xx-cast-mac.dmg"
