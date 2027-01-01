package com.rgcast.tv;

import android.hardware.usb.*;
import java.io.IOException;
import java.net.*;

/** The console on a USB cable: carries its packets to and from a local UDP port, so Receiver works the same as over Wi-Fi (other end: ../console/usbshare.py). */
final class UsbLink {
    private final UsbDeviceConnection usb; private final UsbInterface face; private final DatagramSocket sock; private UsbEndpoint in, out;
    private volatile SocketAddress viewer; private volatile boolean stop; private final Thread down, up;

    static UsbDevice find(UsbManager m) {
        for (UsbDevice d : m.getDeviceList().values()) if (d.getVendorId() == 0x1d6b && d.getProductId() == 0x0105 && d.getInterfaceCount() > 0) {
            UsbInterface f = d.getInterface(0);
            if (f.getInterfaceClass() == 0xff && f.getInterfaceSubclass() == 0x52 && f.getInterfaceProtocol() == 0x47) return d;
        }
        return null;
    }
    UsbLink(UsbManager m, UsbDevice d) throws IOException {
        face = d.getInterface(0);
        for (int i = 0; i < face.getEndpointCount(); i++) { UsbEndpoint e = face.getEndpoint(i); if (e.getDirection() == UsbConstants.USB_DIR_IN) in = e; else out = e; }
        usb = m.openDevice(d);
        if (usb == null || in == null || out == null || !usb.claimInterface(face, true)) { if (usb != null) usb.close(); throw new IOException("the USB cable is busy"); }
        try { sock = new DatagramSocket(new InetSocketAddress("127.0.0.1", Wire.PORT)); } catch (SocketException e) { usb.close(); throw e; }
        (down = new Thread(this::down, "usb in")).start(); (up = new Thread(this::up, "usb out")).start();
    }
    private void down() {
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_DISPLAY);
        byte[] b = new byte[16384]; DatagramPacket p = new DatagramPacket(b, 0);
        while (!stop) {
            int n = usb.bulkTransfer(in, b, b.length, 500); SocketAddress to = viewer;
            if (n < 0) android.os.SystemClock.sleep(5); // nothing came, or the cable is out
            if (to == null) continue;
            for (int at = 0, len; (len = Wire.batched(b, at, n)) >= 0; at += 2 + len) if (len > 0) { p.setData(b, at + 2, len); p.setSocketAddress(to); try { sock.send(p); } catch (IOException ignored) { } }
        }
    }
    private void up() {
        byte[] b = new byte[500]; DatagramPacket p = new DatagramPacket(b, b.length);
        while (!stop) try { p.setLength(b.length); sock.receive(p); viewer = p.getSocketAddress(); usb.bulkTransfer(out, b, p.getLength(), 200); } catch (IOException ignored) { }
    }
    void close() {
        stop = true; sock.close();
        try { down.join(1000); up.join(1000); } catch (InterruptedException ignored) { } // never close the connection under a running transfer
        usb.releaseInterface(face); usb.close();
    }
}
