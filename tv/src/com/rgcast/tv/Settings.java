package com.rgcast.tv;

/** The same settings as on a computer (see ../src/settings.rs). No Android classes here, so test/WireTest.java runs on the Mac. */
final class Settings {
    static final String[] NAME = {"Quality", "Resolution", "Frame rate", "Volume", "Sound delay", "Picture", "Numbers"};
    static final String[][] ALL = {{"Auto", "Best", "Good", "Low data"}, {"Full", "Half"}, {"60", "30"}, {"Off", "25%", "50%", "75%", "100%"}, {"Short", "Normal", "Long"}, {"Fit", "Exact", "Stretch"}, {"Hidden", "Shown"}};
    final int[] pick = {0, 0, 0, 4, 1, 0, 0};

    /** The byte that tells the console: sound, quality, half size, half frame rate. */
    byte flags() { return (byte) ((pick[3] > 0 ? 1 : 0) | pick[0] << 1 | pick[1] << 3 | pick[2] << 4); }
    float volume() { return pick[3] / 4f; }
    int delayMs() { return new int[]{20, 35, 80}[pick[4]]; }
    /** -1 and 1 stop at the ends; 0 goes to the next choice and round again. */
    void change(int row, int by) { int n = ALL[row].length; pick[row] = by == 0 ? (pick[row] + 1) % n : Math.max(0, Math.min(n - 1, pick[row] + by)); }
    String save() { StringBuilder s = new StringBuilder(); for (int v : pick) s.append(v).append(' '); return s.toString().trim(); }
    void load(String s) {
        String[] t = s.trim().split(" ");
        for (int i = 0; i < Math.min(t.length, pick.length); i++) try { int v = Integer.parseInt(t[i]); if (v >= 0 && v < ALL[i].length) pick[i] = v; } catch (NumberFormatException ignored) { }
    }
}
