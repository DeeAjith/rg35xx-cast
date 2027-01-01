#!/bin/sh
# Ports > TV Share USB: shares to RG35XX Cast on a TV box through the USB cable. Open it again to stop.
# "stop" as an argument only stops.
D=/userdata/system/rgcast; ON=/var/run/rgcast.on
running() { pgrep -f "^python3 $D/usbshare.py" >/dev/null; }
if running; then
  pkill -TERM -f "^python3 $D/usbshare.py"; sleep 1; python3 $D/usbshare.py --restore
  M="TV SHARE OVER USB IS OFF"
elif [ "$1" = stop ]; then exit 0
else
  pgrep -x rgcast-send >/dev/null || { sh /userdata/system/services/rgcast start; sleep 1; }
  [ -e $ON ] || pkill -USR1 -x rgcast-send
  setsid python3 $D/usbshare.py >/tmp/usbshare.log 2>&1 </dev/null &
  sleep 2
  if running; then M="TV SHARE OVER USB IS ON - OPEN RG35XX CAST ON YOUR TV"; else M="TV SHARE OVER USB COULD NOT START"; python3 $D/usbshare.py --restore; fi
fi
[ "$1" = stop ] || (sleep 2; curl -s -m 2 -X POST -d "$M" http://127.0.0.1:1234/notify) >/dev/null 2>&1 &
