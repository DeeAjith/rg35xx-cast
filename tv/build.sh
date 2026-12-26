#!/bin/bash
# Builds "RG35XX Cast.apk"; with an address, also installs it: ./build.sh 192.168.0.94
set -euo pipefail; cd "$(dirname "$0")"
S=${ANDROID_HOME:-}; [ -f "$S/platforms/android-34/android.jar" ] || S=/opt/homebrew/share/android-commandlinetools; B=$S/build-tools/34.0.0; J=$S/platforms/android-34/android.jar; K=~/.android/debug.keystore
rm -rf build; mkdir -p build/test build/cls
javac -nowarn -d build/test src/com/rgcast/tv/Wire.java src/com/rgcast/tv/Settings.java test/WireTest.java && java -cp build/test com.rgcast.tv.WireTest
javac -nowarn --release 11 -cp "$J" -d build/cls src/com/rgcast/tv/*.java
$B/d8 --release --min-api 26 --lib "$J" --output build build/cls/com/rgcast/tv/*.class
$B/aapt2 compile --dir res -o build/res.zip
$B/aapt2 link -I "$J" --manifest AndroidManifest.xml -o build/a.apk build/res.zip
(cd build && zip -q a.apk classes.dex)
$B/zipalign -f 4 build/a.apk build/b.apk
$B/apksigner sign --ks "$K" --ks-pass pass:android --out "RG35XX Cast.apk" build/b.apk
rm -f "RG35XX Cast.apk.idsig"; ls -l "RG35XX Cast.apk"
[ $# -eq 0 ] || { adb connect "$1:5555"; adb -s "$1:5555" install -r "RG35XX Cast.apk"; adb -s "$1:5555" shell cmd package compile -m speed -f com.rgcast.tv; } # compile now: no slow first minute
