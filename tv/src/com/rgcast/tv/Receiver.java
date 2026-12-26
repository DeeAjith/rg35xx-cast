package com.rgcast.tv;

import android.graphics.*;
import android.media.*;
import android.os.Process;
import java.net.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;

/** Finds the console, receives its screen and sound over UDP, and asks again for whatever got lost. */
final class Receiver {
    interface Listener { void size(int w, int h); void state(String s); void stats(String s); }

    final Object lock = new Object(); // guards picture and fresh
    Bitmap picture; boolean fresh;
    private final String fixed; private final Listener ui; private volatile boolean stop;
    private volatile byte flags; private volatile float gain;

    Receiver(String fixedHost, Settings s, Listener ui) {
        fixed = fixedHost; this.ui = ui; set(s);
        new Thread(this::net, "net").start(); new Thread(this::speaker, "sound").start();
    }
    void set(Settings s) { flags = s.flags(); gain = s.volume(); synchronized (ring) { hold = 96 * s.delayMs(); most = hold + 96 * 95; if (head - tail > hold) tail = head - hold; } }
    void close() { stop = true; synchronized (lock) { lock.notifyAll(); } synchronized (ring) { ring.notifyAll(); } }
    boolean closed() { return stop; }

    // ---- network and picture
    private Canvas canvas; private volatile int w, h;
    /** Unpacks bands off the network thread. A band always goes to the same painter, so its pictures stay in order. */
    private final class Painter {
        final ExecutorService run = Executors.newSingleThreadExecutor(r -> new Thread(() -> { Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY); r.run(); }, "paint"));
        byte[] raw = {}; int[] row = {}; final Rect from = new Rect(), to = new Rect(); final BitmapFactory.Options reuse = new BitmapFactory.Options();
        boolean paint(int codec, int y, byte[] data) {
            int bh = Math.min(Wire.BAND, h - y); if (bh <= 0) return false; // left over from a larger screen
            if (row.length != w * Wire.BAND) { raw = new byte[(w * 4 + 4096) * Wire.BAND]; row = new int[w * Wire.BAND]; reuse.inMutable = true; reuse.inBitmap = null; }
            if (codec == Wire.LZ4) {
                int n = Wire.unlz4(data, data.length, raw), pitch = n / bh; // rows may carry padding at the end
                if (n < 0 || pitch < w * 4) return false;
                for (int r = 0, o = 0; r < bh; r++) for (int i = r * pitch, e = i + w * 4; i < e; i += 4)
                    row[o++] = 0xff000000 | (raw[i + 2] & 255) << 16 | (raw[i + 1] & 255) << 8 | (raw[i] & 255);
                synchronized (lock) { picture.setPixels(row, 0, w, 0, y, w, bh); }
                return true;
            }
            Bitmap d;
            try { d = BitmapFactory.decodeByteArray(data, 0, data.length, reuse); } catch (IllegalArgumentException e) { reuse.inBitmap = null; return false; }
            if (d == null) return false;
            reuse.inBitmap = d;
            if (d.getWidth() != w || d.getHeight() != bh) { reuse.inBitmap = null; return false; }
            from.set(0, 0, w, bh); to.set(0, y, w, y + bh);
            synchronized (lock) { canvas.drawBitmap(d, from, to, null); }
            return true;
        }
    }
    private final Painter[] painters = {new Painter(), new Painter(), new Painter()};
    private final AtomicInteger waiting = new AtomicInteger(); private final AtomicLong busy = new AtomicLong();

    private void net() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY);
        try (DatagramSocket sock = new DatagramSocket()) {
            sock.setBroadcast(true); sock.setSoTimeout(4); sock.setReceiveBufferSize(4 << 20);
            InetSocketAddress peer = null; int session = 0, received = 0, echo = 0, top = 0, lost = 0, frames = 0, bytes = 0;
            AtomicIntegerArray have = new AtomicIntegerArray(0); Wire.Joiner[] join = {}; boolean dirty = false, searching = true;
            long told = 0, heard = 0, hello = 0, since = 0, sec = now();
            byte[] b = new byte[2048]; DatagramPacket p = new DatagramPacket(b, b.length);
            ui.state("Looking for the console...");
            while (!stop) {
                boolean got = true; p.setLength(b.length);
                try { sock.receive(p); } catch (SocketTimeoutException e) { got = false; }
                long t = now(), t0 = System.nanoTime(); int n = p.getLength();
                if (got && n == 13 && b[0] == Wire.INFO && (peer == null || peer.equals(p.getSocketAddress()))) {
                    int s = Wire.i32(b, 1), nw = Wire.i32(b, 5), nh = Wire.i32(b, 9);
                    if (nw <= 0 || nh <= 0 || nw > 4096 || nh > Wire.BAND * Wire.MAX_BANDS) continue;
                    heard = t; peer = (InetSocketAddress) p.getSocketAddress();
                    if (s != session || searching) {
                        session = s; received = echo = top = 0; have = new AtomicIntegerArray((nh + Wire.BAND - 1) / Wire.BAND); searching = false; told = 0; aseq = 0;
                        join = new Wire.Joiner[have.length()]; for (int i = 0; i < join.length; i++) join[i] = new Wire.Joiner();
                        for (Painter q : painters) q.run.submit(() -> { }).get(); // let bands of the old size finish first
                        resize(nw, nh); ui.size(nw, nh); ui.state(null);
                    }
                } else if (got && peer != null && peer.equals(p.getSocketAddress())) {
                    heard = t;
                    if (b[0] == Wire.VIDEO && n > Wire.VHEAD) {
                        int band = b[2] & 255, frag = b[3] & 255, frags = b[4] & 255, ver = Wire.i32(b, 8), sent = Wire.i32(b, 16);
                        if (Wire.u16(b, 6) != (session & 0xffff) || band >= have.length() || frag >= frags) continue;
                        received++; echo = Wire.i32(b, 12); bytes += n;
                        if (sent > top) { lost += sent - top - 1; top = sent; } else if (lost > 0) lost--;
                        if (ver >= have.get(band)) {
                            byte[] whole = join[band].push(ver, b[1], frag, frags, b, n);
                            if (whole != null) {
                                Painter q = painters[band % painters.length]; int codec = b[1]; AtomicIntegerArray mine = have;
                                waiting.incrementAndGet(); if (!dirty) { dirty = true; since = t; }
                                q.run.execute(() -> {
                                    long t1 = System.nanoTime();
                                    try { if (q.paint(codec, band * Wire.BAND, whole)) mine.set(band, ver); }
                                    finally { busy.addAndGet(System.nanoTime() - t1); if (waiting.decrementAndGet() == 0 && ended) { ended = false; show(); } }
                                });
                            }
                        }
                        if (b[5] != 0 && dirty) { dirty = false; frames++; end(); }
                    } else if (b[0] == Wire.AUDIO && n == 965) sound(b);
                }
                if (dirty && t - since > 20) { dirty = false; frames++; end(); } // the frame's last piece got lost
                if (peer != null) {
                    if (t - told >= 10) { told = t; send(sock, Wire.status(session, received, echo, flags, versions(have)), peer); }
                    if (t - heard > 2000) { peer = null; searching = true; ui.state("Connection lost. Looking for the console..."); }
                } else if (t - hello > 500) {
                    hello = t; send(sock, Wire.status(0, 0, 0, flags, new int[0]), new InetSocketAddress(fixed != null ? fixed : "255.255.255.255", Wire.PORT));
                }
                busy.addAndGet(System.nanoTime() - t0);
                if (t - sec >= 1000) {
                    if (peer != null) ui.stats(String.format("%d fps  %.1f Mbit/s  lost %d  sound %d ms, gaps %d  load %d%%", frames * 1000L / (t - sec), bytes * 8e-3 / (t - sec), lost, held() / 96, gaps, busy.get() / 10000 / (t - sec)));
                    sec = t; frames = bytes = lost = gaps = 0; busy.set(0);
                }
            }
        } catch (InterruptedException | ExecutionException ignored) {
        } catch (java.io.IOException e) { ui.state("Network problem: " + e.getMessage()); }
        for (Painter q : painters) q.run.shutdownNow();
    }
    private static int[] versions(AtomicIntegerArray a) { int[] v = new int[a.length()]; for (int i = 0; i < v.length; i++) v[i] = a.get(i); return v; }
    /** A whole frame has arrived: show it once its last band is painted. */
    private volatile boolean ended;
    private void end() { ended = true; if (waiting.get() == 0 && ended) { ended = false; show(); } }
    private static long now() { return android.os.SystemClock.elapsedRealtime(); }
    /** A send fails while Wi-Fi is away; the next try comes by itself. */
    private static void send(DatagramSocket s, byte[] d, InetSocketAddress to) { try { s.send(new DatagramPacket(d, d.length, to)); } catch (java.io.IOException ignored) { } }

    private void resize(int nw, int nh) {
        synchronized (lock) { w = nw; h = nh; picture = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888); picture.eraseColor(Color.BLACK); picture.setHasAlpha(false); canvas = new Canvas(picture); }
    }
    private void show() { synchronized (lock) { fresh = true; lock.notifyAll(); } }

    // ---- sound: 48 kHz stereo in 5 ms packets
    private static final int CHUNK = 480; private volatile int most = 96 * 130; // samples: 5 ms, 130 ms
    private final short[] ring = new short[1 << 15]; private int head, tail; private volatile int gaps; private int aseq; private volatile int hold = 96 * 35; // ms in hand before playing; grows to 80 where Wi-Fi is uneven
    private int held() { synchronized (ring) { return head - tail; } }
    private void sound(byte[] b) {
        int q = Wire.i32(b, 1);
        if (q <= aseq && aseq - q <= 400) return; // the second copy of a packet we have
        aseq = q;
        synchronized (ring) {
            for (int i = 0; i < CHUNK; i++) ring[head++ & ring.length - 1] = (short) Wire.u16(b, 5 + i * 2);
            if (head - tail > most) tail = head - hold;
            ring.notifyAll();
        }
    }
    private void speaker() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO);
        int min = AudioTrack.getMinBufferSize(48000, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT);
        AudioTrack t = new AudioTrack.Builder().setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY).setBufferSizeInBytes(min)
            .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).build())
            .setAudioFormat(new AudioFormat.Builder().setSampleRate(48000).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build()).build();
        t.play(); short[] c = new short[CHUNK]; boolean playing = false; float loud = 1;
        try {
            while (!stop) {
                synchronized (ring) {
                    if (playing && head - tail < CHUNK) { ring.wait(8); if (head - tail < CHUNK) { playing = false; gaps++; hold = Math.max(hold, Math.min(hold + 96 * 5, 96 * 80)); most = hold + 96 * 95; } }
                    while (!playing && !stop) { if (head - tail >= hold) playing = true; else ring.wait(200); }
                    for (int i = 0; i < CHUNK; i++) c[i] = ring[tail++ & ring.length - 1];
                }
                if (loud != gain) t.setVolume(loud = gain);
                t.write(c, 0, CHUNK);
            }
        } catch (InterruptedException ignored) { }
        t.release();
    }
}
