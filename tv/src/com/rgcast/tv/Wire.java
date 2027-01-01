package com.rgcast.tv;

import java.util.Arrays;

/** The rgcast wire format (see ../src/lib.rs). No Android classes here, so test/WireTest.java runs on the Mac. */
final class Wire {
    static final int PORT = 8090, BAND = 32, MAX_BANDS = 64, VHEAD = 20;
    static final byte VIDEO = 1, AUDIO = 2, INFO = 3, LZ4 = 0;

    static int u16(byte[] b, int i) { return (b[i] & 255) | (b[i + 1] & 255) << 8; }
    static int i32(byte[] b, int i) { return u16(b, i) | u16(b, i + 2) << 16; }
    static void put(byte[] b, int i, int v) { for (int k = 0; k < 4; k++) b[i + k] = (byte) (v >> 8 * k); }

    /** "I am here, and this is what I have". */
    static byte[] status(int session, int received, int echo, byte flags, int[] have) {
        byte[] o = new byte[18 + have.length * 4];
        o[0] = 'R'; o[1] = 'G'; o[2] = 'C'; o[3] = '1';
        put(o, 4, session); put(o, 8, received); put(o, 12, echo); o[16] = flags; o[17] = (byte) have.length;
        for (int i = 0; i < have.length; i++) put(o, 18 + i * 4, have[i]);
        return o;
    }

    /** Size of the packet at `at` in a USB batch of n bytes ([u16 size][packet]...), or -1 at its end. */
    static int batched(byte[] b, int at, int n) { if (at + 2 > n) return -1; int len = u16(b, at); return at + 2 + len > n ? -1 : len; }

    /** One LZ4 block. Returns the unpacked size, or -1 if the data is damaged or does not fit. */
    static int unlz4(byte[] in, int n, byte[] out) {
        int i = 0, o = 0;
        try {
            while (i < n) {
                int t = in[i++] & 255, len = t >> 4;
                if (len == 15) { int x; do { x = in[i++] & 255; len += x; } while (x == 255); }
                if (len > n - i) return -1;
                System.arraycopy(in, i, out, o, len); i += len; o += len;
                if (i == n) return o;
                int back = u16(in, i); i += 2;
                if (back == 0 || back > o) return -1;
                len = t & 15;
                if (len == 15) { int x; do { x = in[i++] & 255; len += x; } while (x == 255); }
                len += 4;
                if (len < 0 || len > out.length - o) return -1;
                // the source may overlap what is being written: copy in runs that double
                for (int from = o - back, done = 0; done < len; ) { int c = Math.min(len - done, back + done); System.arraycopy(out, from, out, o + done, c); done += c; }
                o += len;
            }
        } catch (IndexOutOfBoundsException e) { return -1; }
        return -1;
    }

    /** Collects the pieces of one band. */
    static final class Joiner {
        private int version, codec, count; private byte[][] part = new byte[0][];
        byte[] push(int ver, int cod, int frag, int frags, byte[] b, int n) {
            if (ver != version || cod != codec || frags != part.length) {
                if (ver < version) return null; // late piece of an older picture
                version = ver; codec = cod; count = 0; part = new byte[frags][];
            }
            if (part[frag] == null) { part[frag] = Arrays.copyOfRange(b, VHEAD, n); count++; }
            if (count < frags) return null;
            int size = 0; for (byte[] p : part) size += p.length;
            byte[] all = new byte[size]; int at = 0;
            for (byte[] p : part) { System.arraycopy(p, 0, all, at, p.length); at += p.length; }
            part = new byte[frags][]; count = 0;
            return all;
        }
    }
}
