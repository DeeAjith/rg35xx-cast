<img src="mac/icon.png" width="96" align="right" alt="">

# RG35XX Cast

Play on your Anbernic RG35XX Pro and see it on a TV or computer, over Wi-Fi or a USB cable, with sound. Nothing goes through the internet: the console sends its picture straight to the app.

- **Fast.** 60 frames a second at the console's own 640x480. A part of the picture that stops moving turns pixel-exact.
- **Finds the console by itself** when both are on the same network.
- **Hold MENU** on the console for options: turn its display off while you play on the TV, choose where the sound plays, stop sharing.
- **Works over a USB cable too**, on Android TV, Mac and Linux. No Wi-Fi needed.
- **Settings in every app**: picture quality, resolution, 60 or 30 frames, sound, volume and delay.

View only: you play with the console's own buttons.

## Download

From the [latest release](https://github.com/DeeAjith/rg35xx-cast/releases/latest):

| For | File |
| --- | --- |
| The console (needed) | `rg35xx-cast-console.tar.gz` |
| Android TV and TV boxes, Android 8 or later | `rg35xx-cast-androidtv.apk` |
| Mac, macOS 13 or later, Apple and Intel | `rg35xx-cast-mac.dmg` |
| Windows 10 and 11 | `rg35xx-cast-windows.exe` |
| Linux, x86_64 and aarch64 | `rg35xx-cast-linux-….tar.gz` |

The apps aren't signed with a paid certificate. The first time, macOS needs **System Settings > Privacy & Security > Open Anyway**, and Windows needs **More info > Run anyway**.

## Set up the console

Made and tested on the RG35XX Pro with [Knulli](https://knulli.org) scarab. Other Knulli handhelds with the same H700 chip and a 640x480 screen may work, but nobody has tried them yet.

1. Copy `rg35xx-cast-console.tar.gz` to the console's `/userdata` folder (network share, or `scp`).
2. Connect with SSH and run:

   ```sh
   cd /userdata && tar xzf rg35xx-cast-console.tar.gz && sh rg35xx-cast-console/install.sh
   ```

It adds a user service called `rgcast` and a **TV Share** entry in Ports. To remove it, run `knulli-services disable rgcast` and delete `/userdata/system/rgcast`, `/userdata/system/services/rgcast`, `/userdata/roms/ports/TV Share.sh` and `/userdata/roms/ports/TV Share USB.sh`.

## Use it

1. On the console, hold **MENU** for a second, let go, and choose **Turn on TV Share**. It is off after every restart.
2. Open RG35XX Cast on the TV or computer.

**With a USB cable:** connect the console's USB-C port to the TV box or computer, then open **Ports > TV Share USB** on the console. Open it again to stop. The app uses the cable by itself and goes back to Wi-Fi when you unplug it. To stay on Wi-Fi on a computer, press S and set **Connection** to **Wi-Fi**. On Linux your user needs access to the USB device (a udev rule for `1d6b:0105`). Windows is untested.

| Keys on a computer | |
| --- | --- |
| S or right-click | settings |
| F | full screen |
| M | sound on or off |
| Esc | quit |

On a TV, the remote's OK button opens the menu and Back leaves.

**Who can watch:** there is no password and no encryption. Anyone on your network with the app can watch while TV Share is on, but not control the console. Use it on networks you trust.

**It can't find the console?** Guest networks and virtual machines often block the search. Give the address instead: `rg35xx-cast 192.168.1.20` (the console shows it under Network Settings).

## How it works

`rgcast-send` reads the framebuffer after each refresh, splits it into bands, and sends only the bands that changed over UDP port 8090. Small changes go out exact (LZ4), big ones as JPEG through the system's libturbojpeg. A lost packet costs one band for one frame, never a pause. Quality and frame rate follow what the network can carry. Sound is recorded from PipeWire and sent uncompressed.

`src/lib.rs` has the wire format, `tv/` is a small Java copy of the viewer for Android.

## Build

```sh
cargo run --release                         # the viewer
cargo run --release --bin rgcast-send -- --test   # a moving test picture, no console needed
cargo test
./build.sh                                  # every download, on a Mac
```

## Licence

[MIT](LICENSE). Not connected with Anbernic or Knulli.
