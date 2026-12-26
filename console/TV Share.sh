#!/bin/sh
# Ports > TV Share: turns sharing to RG35XX Cast (TV or computer) on or off. Holding MENU does the same from anywhere.
ON=/var/run/rgcast.on
pgrep -x rgcast-send >/dev/null || { sh /userdata/system/services/rgcast start; sleep 1; }
pkill -USR1 -x rgcast-send; sleep 1
if ! pgrep -x rgcast-send >/dev/null; then M="TV SHARE COULD NOT START"
elif [ -e $ON ]; then M="TV SHARE IS ON - OPEN RG35XX CAST ON YOUR TV"
else M="TV SHARE IS OFF"; fi
(sleep 2; curl -s -m 2 -X POST -d "$M" http://127.0.0.1:1234/notify) >/dev/null 2>&1 &
