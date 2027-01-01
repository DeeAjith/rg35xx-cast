#!/bin/sh
# Installs or updates TV Share on a Knulli console. Run it on the console, from the unpacked folder: sh install.sh
set -e; cd "$(dirname "$0")"
[ -d /userdata/system ] && [ "$(uname -m)" = aarch64 ] || { echo "Run this on the console (Knulli, 64-bit)."; exit 1; }
S=/userdata/system; P=/userdata/roms/ports
mkdir -p $S/rgcast $S/services $P/Imgs
[ -e $S/services/rgcast ] && sh $S/services/rgcast stop >/dev/null 2>&1 || true
cp rgcast-send $S/rgcast/new; chmod +x $S/rgcast/new; mv $S/rgcast/new $S/rgcast/rgcast-send
cp rgcast.service $S/services/rgcast; cp usbshare.py $S/rgcast/; cp "TV Share.sh" "TV Share USB.sh" $P/; cp tv-share.png $P/Imgs/; chmod +x $S/services/rgcast "$P/TV Share.sh" "$P/TV Share USB.sh"
knulli-services enable rgcast; sh $S/services/rgcast start; sleep 1
pgrep -x rgcast-send >/dev/null || { echo "TV Share did not start. This console may not be supported."; exit 1; }
grep -qs "<path>./TV Share USB.sh</path>" $P/gamelist.xml || curl -s -m 5 -X POST --data-binary @tvshare.xml http://127.0.0.1:1234/addgames/ports >/dev/null || echo "Refresh the game list to see Ports > TV Share."
echo "Installed. Hold MENU for 1 second, let go, and choose Turn on TV Share. For a USB cable, open Ports > TV Share USB instead."
