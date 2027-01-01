#!/usr/bin/env python3
"""TV Share over the USB cable: carries rgcast's packets between rgcast-send (UDP 8090 on this console) and the TV app.
The kernel has no USB network gadget, so this is a FunctionFS function with one bulk pipe each way.
To the TV: batches of [u16 length][packet]; a zero length is padding. From the TV: one packet per transfer.
A second interface is a plain USB remote (HID) with volume keys, which the TV box understands by itself: send b"\x02" (louder) or b"\x03" (softer) to UDP 127.0.0.1:8092.
Run through "TV Share USB.sh". --restore puts the console's normal USB mode (ADB) back. --check: self-test anywhere."""
import glob, os, signal, socket, struct, subprocess, sys, threading, time

G, NAME, MNT = "/sys/kernel/config/usb_gadget/g1", "usbshare", "/dev/ffs-usbshare" # this kernel allows one gadget, so g1 is borrowed
MOST = 16384 - 1500                                                                  # the TV reads 16 KB at a time

KEYS = bytes.fromhex("050c0901a101150026ff0319002aff03751095018100c0")                # one 16-bit "consumer control" key
HID = struct.pack("<BBHBBBH", 9, 0x21, 0x0111, 0, 1, 0x22, len(KEYS))

def descriptors():
    remote = lambda interval: struct.pack("<9B", 9, 4, 1, 0, 1, 3, 0, 0, 0) + HID + struct.pack("<BBBBHB", 7, 5, 0x83, 3, 8, interval)
    iface = struct.pack("<9B", 9, 4, 0, 0, 2, 0xFF, 0x52, 0x47, 0)
    eps = lambda size: b"".join(struct.pack("<BBBBHB", 7, 5, a, 2, size, 0) for a in (0x81, 0x02))
    body = struct.pack("<II", 6, 6) + iface + eps(64) + remote(8) + iface + eps(512) + remote(7)
    return struct.pack("<III", 3, 12 + len(body), 3) + body

def pad(batch):
    """A transfer ends with a short USB packet, so its size must not be a multiple of 512 (or 64)."""
    return batch + b"\0\0" if len(batch) % 64 == 0 else batch

def put(path, text):
    with open(path, "w") as f: f.write(text)

def use(name, product):
    """Point the one gadget at this function and plug it in."""
    try: put(f"{G}/UDC", "\n")
    except OSError: pass                                                             # was not plugged in
    for p in glob.glob(f"{G}/configs/b.1/*"):
        if os.path.islink(p): os.unlink(p)
    put(f"{G}/idProduct", product)
    os.symlink(f"{G}/functions/ffs.{name}", f"{G}/configs/b.1/ffs.{name}")
    put(f"{G}/UDC", os.listdir("/sys/class/udc")[0])

def events(ep0):
    while True:
        try: ev = os.read(ep0, 12)
        except OSError: time.sleep(.01); continue
        if len(ev) == 12 and ev[8] == 4:
            typ, req, val, _, n = struct.unpack("<BBHHH", ev[:8])
            data = {(6, 0x22): KEYS, (6, 0x21): HID}.get((req, val >> 8)) if typ & 0x80 else None
            try:
                if typ & 0x80: os.write(ep0, data[:n]) if data else os.read(ep0, 0)  # the wrong direction refuses a request we don't know
                else: os.read(ep0, n)
            except OSError: pass
        elif len(ev) == 12: print("usb event", ev[8], flush=True)

def from_tv(ep, sock):
    while True:
        try: d = os.read(ep, 512)
        except OSError: time.sleep(.1); continue
        try:
            if d: sock.send(d)
        except OSError: pass                                                         # rgcast-send is not running

def remote(ep):
    """Volume keys for the TV, asked for by rgpad.py."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("127.0.0.1", 8092))
    while True:
        key = {b"\x02": 0xE9, b"\x03": 0xEA}.get(s.recv(8))
        try:
            if key: os.write(ep, struct.pack("<H", key)); os.write(ep, b"\0\0")
        except OSError: pass

def main():
    for d in (f"{G}/functions/ffs.{NAME}", MNT): os.makedirs(d, exist_ok=True)
    if not os.path.ismount(MNT): subprocess.run(["mount", "-t", "functionfs", NAME, MNT], check=True)
    ep0 = os.open(f"{MNT}/ep0", os.O_RDWR)
    os.write(ep0, descriptors()); os.write(ep0, struct.pack("<IIII", 2, 16, 0, 0))
    out, inn, keys = (os.open(f"{MNT}/ep{i}", os.O_RDWR) for i in (1, 2, 3))
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1 << 20)
    sock.connect(("127.0.0.1", 8090))
    threading.Thread(target=events, args=(ep0,), daemon=True).start()
    threading.Thread(target=from_tv, args=(inn, sock), daemon=True).start()
    threading.Thread(target=remote, args=(keys,), daemon=True).start()
    use(NAME, "0x0105"); print("ready", flush=True)
    while True:
        try: d = sock.recv(2048)
        except OSError: time.sleep(.2); continue
        batch = bytearray()
        while True:                                                                  # everything that is already waiting goes along
            batch += struct.pack("<H", len(d)) + d
            if len(batch) > MOST: break
            try: d = sock.recv(2048, socket.MSG_DONTWAIT)
            except OSError: break
        try: os.write(out, pad(batch))
        except OSError: time.sleep(.1)                                               # unplugged

if __name__ == "__main__":
    if "--check" in sys.argv:
        d = descriptors(); assert struct.unpack("<I", d[4:8])[0] == len(d) == 20 + 2 * 48
        assert all(len(pad(bytes(n))) % 64 for n in range(1, 2000)); print("ok"); sys.exit()
    if "--restore" in sys.argv: use("adb", "0x0104"); sys.exit()
    signal.signal(signal.SIGTERM, lambda *_: os._exit(0))                            # closing ep0 unplugs the gadget
    main()
