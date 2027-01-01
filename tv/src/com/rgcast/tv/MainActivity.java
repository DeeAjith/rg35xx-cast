package com.rgcast.tv;

import android.app.*;
import android.content.*;
import android.graphics.*;
import android.hardware.usb.*;
import android.net.wifi.WifiManager;
import android.os.*;
import android.util.Log;
import android.view.*;
import android.widget.*;

/** Full screen picture of the console. OK (or a tap) opens the settings, Back leaves. Start it on the console, play on the console. */
public class MainActivity extends Activity implements Receiver.Listener, SurfaceHolder.Callback {
    private SurfaceView view; private TextView message, numbers; private Receiver rx; private WifiManager.WifiLock wifi; private int w = 640, h = 480;
    private UsbManager usb; private UsbLink link; private SurfaceHolder live; private boolean asked; private static final String ALLOWED = "com.rgcast.tv.USB";
    private final BroadcastReceiver plug = new BroadcastReceiver() { @Override public void onReceive(Context c, Intent i) { if (UsbManager.ACTION_USB_DEVICE_DETACHED.equals(i.getAction())) asked = false; cable(); } };
    private final Settings set = new Settings(); private LinearLayout menu; private int row;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        set.load(getPreferences(MODE_PRIVATE).getString("settings", ""));
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        FrameLayout root = new FrameLayout(this);
        view = new SurfaceView(this) {
            @Override protected void onMeasure(int ws, int hs) { // as large as fits, keeping the console's shape
                int mw = MeasureSpec.getSize(ws), mh = MeasureSpec.getSize(hs); float k = Math.min((float) mw / w, (float) mh / h);
                if (set.pick[5] == 2) { setMeasuredDimension(mw, mh); return; }
                if (set.pick[5] == 1 && k >= 1) k = (float) Math.floor(k);
                setMeasuredDimension(Math.round(w * k), Math.round(h * k));
            }
        };
        view.getHolder().setFixedSize(w, h); // the video hardware does the enlarging
        view.getHolder().addCallback(this);
        root.addView(view, new FrameLayout.LayoutParams(-1, -1, Gravity.CENTER));
        message = text(28); root.addView(message, new FrameLayout.LayoutParams(-2, -2, Gravity.CENTER)); message.setGravity(Gravity.CENTER);
        numbers = text(16); numbers.setVisibility(View.GONE); numbers.setBackgroundColor(0xb0000000); root.addView(numbers, new FrameLayout.LayoutParams(-2, -2, Gravity.TOP | Gravity.START));
        menu = new LinearLayout(this); menu.setOrientation(LinearLayout.VERTICAL); menu.setBackgroundColor(0xf01e1648); menu.setPadding(24, 16, 24, 16); menu.setVisibility(View.GONE);
        for (int i = 0; i < Settings.NAME.length; i++) { TextView t = text(20); int n = i; t.setOnClickListener(v -> { row = n; change(0); }); t.setFocusable(false); menu.addView(t, new LinearLayout.LayoutParams(-1, -2)); }
        TextView help = text(14); help.setTextColor(0xff9a8cc8); help.setText("Arrows: change   Back: close"); menu.addView(help);
        root.addView(menu, new FrameLayout.LayoutParams(-2, -2, Gravity.CENTER));
        root.setOnClickListener(v -> open(menu.getVisibility() == View.GONE)); root.setFocusable(false); // the remote goes to onKeyDown
        setContentView(root); show();
        root.setSystemUiVisibility(View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_LAYOUT_STABLE);
        wifi = ((WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE)).createWifiLock(Build.VERSION.SDK_INT >= 29 ? WifiManager.WIFI_MODE_FULL_LOW_LATENCY : WifiManager.WIFI_MODE_FULL_HIGH_PERF, "rgcast");
        usb = (UsbManager) getSystemService(Context.USB_SERVICE);
        IntentFilter f = new IntentFilter(ALLOWED); f.addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED); f.addAction(UsbManager.ACTION_USB_DEVICE_DETACHED);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(plug, f, Context.RECEIVER_NOT_EXPORTED); else registerReceiver(plug, f);
    }
    @Override protected void onDestroy() { unregisterReceiver(plug); super.onDestroy(); }
    @Override protected void onNewIntent(Intent i) { super.onNewIntent(i); cable(); } // plugged in while open
    /** A cable went in or out, or its use was allowed: change over between cable and Wi-Fi. */
    private void cable() { if (live != null && (link != null) != (ready() != null)) { SurfaceHolder s = live; end(); begin(s); } }
    /** The console on the cable, if we may use it; asks once if not. */
    private UsbDevice ready() {
        UsbDevice d = usb == null ? null : UsbLink.find(usb); if (d == null || usb.hasPermission(d)) return d;
        if (!asked) { asked = true; usb.requestPermission(d, PendingIntent.getBroadcast(this, 0, new Intent(ALLOWED).setPackage(getPackageName()), PendingIntent.FLAG_IMMUTABLE)); }
        return null;
    }
    private TextView text(int sp) { TextView t = new TextView(this); t.setTextSize(sp); t.setTextColor(0xfff7cf5f); t.setTypeface(Typeface.MONOSPACE); t.setPadding(24, 12, 24, 12); return t; }

    @Override public void surfaceCreated(SurfaceHolder s) { // also runs when coming back from another app
        wifi.acquire(); begin(s);
    }
    private void begin(SurfaceHolder s) {
        live = s; UsbDevice d = ready();
        if (d != null) try { link = new UsbLink(usb, d); } catch (java.io.IOException e) { Log.w("rgcast", e); }
        Receiver r = rx = new Receiver(link != null ? "127.0.0.1" : getIntent().getStringExtra("host"), set, this);
        new Thread(() -> draw(r, s), "draw").start();
    }
    @Override public void surfaceChanged(SurfaceHolder s, int f, int w, int h) { }
    @Override public void surfaceDestroyed(SurfaceHolder s) { end(); if (wifi.isHeld()) wifi.release(); }

    private void end() { live = null; rx.close(); if (link != null) { link.close(); link = null; } }

    private void draw(Receiver r, SurfaceHolder s) {
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_DISPLAY);
        try {
            while (true) {
                synchronized (r.lock) { while (!r.fresh && !r.closed()) r.lock.wait(); r.fresh = false; }
                if (r.closed()) return;
                Canvas c = s.lockCanvas(); if (c == null) return;
                try { synchronized (r.lock) { c.drawBitmap(r.picture, null, new Rect(0, 0, c.getWidth(), c.getHeight()), null); } }
                finally { s.unlockCanvasAndPost(c); }
            }
        } catch (InterruptedException | IllegalStateException ignored) { } // the surface went away
    }

    @Override public void size(int nw, int nh) { runOnUiThread(() -> { w = nw; h = nh; view.getHolder().setFixedSize(w, h); view.requestLayout(); }); }
    @Override public void state(String s) { runOnUiThread(() -> { message.setVisibility(s == null ? View.GONE : View.VISIBLE); message.setText(s == null ? "" : s + "\n\nTurn the console on, on the same Wi-Fi\nor on a USB cable with Ports > TV Share USB"); }); }
    @Override public void stats(String s) { Log.i("rgcast", s); runOnUiThread(() -> numbers.setText(s)); }
    @Override public boolean onKeyDown(int k, KeyEvent e) {
        boolean ok = k == KeyEvent.KEYCODE_DPAD_CENTER || k == KeyEvent.KEYCODE_ENTER || k == KeyEvent.KEYCODE_BUTTON_A;
        if (menu.getVisibility() == View.GONE) { if (ok || k == KeyEvent.KEYCODE_MENU) { open(true); return true; } return super.onKeyDown(k, e); }
        int n = Settings.NAME.length;
        if (ok) change(0);
        else if (k == KeyEvent.KEYCODE_DPAD_LEFT) change(-1);
        else if (k == KeyEvent.KEYCODE_DPAD_RIGHT) change(1);
        else if (k == KeyEvent.KEYCODE_DPAD_UP) { row = (row + n - 1) % n; show(); }
        else if (k == KeyEvent.KEYCODE_DPAD_DOWN) { row = (row + 1) % n; show(); }
        else if (k == KeyEvent.KEYCODE_BACK || k == KeyEvent.KEYCODE_MENU) open(false);
        else return super.onKeyDown(k, e);
        return true;
    }
    private void open(boolean yes) { menu.setVisibility(yes ? View.VISIBLE : View.GONE); }
    private void change(int by) {
        set.change(row, by); getPreferences(MODE_PRIVATE).edit().putString("settings", set.save()).apply();
        if (rx != null) rx.set(set);
        view.requestLayout(); show();
    }
    private void show() {
        numbers.setVisibility(set.pick[6] == 1 ? View.VISIBLE : View.GONE);
        for (int i = 0; i < Settings.NAME.length; i++) {
            TextView t = (TextView) menu.getChildAt(i); int v = set.pick[i]; boolean on = i == row;
            t.setText(String.format("%-13s%2s%-8s%2s", Settings.NAME[i], on && v > 0 ? "< " : "", Settings.ALL[i][v], on && v + 1 < Settings.ALL[i].length ? " >" : ""));
            t.setTextColor(on ? 0xff140e32 : 0xffffffff); t.setBackgroundColor(on ? 0xfff7cf5f : 0);
        }
    }
}
