package com.rgcast.tv;

public class WireTest {
    static void check(boolean ok, String what) { if (!ok) throw new AssertionError(what); }
    public static void main(String[] a) throws Exception {
        // "abc" repeated: 3 literals, then an overlapping copy of 9 from 3 back, then 5 literals
        byte[] z = {0x35, 'a', 'b', 'c', 3, 0, 0x50, 'v', 'w', 'x', 'y', 'z'}, out = new byte[64];
        check(Wire.unlz4(z, z.length, out) == 17 && new String(out, 0, 17).equals("abcabcabcabcvwxyz"), "lz4");
        for (int n = 0; n < z.length; n++) { int r = Wire.unlz4(z, n, out); check(r == -1 || r < 17, "cut short"); }
        check(Wire.unlz4(z, z.length, new byte[10]) == -1, "too big for the buffer");
        java.util.Random r = new java.util.Random(1);
        for (int k = 0; k < 200000; k++) { byte[] j = new byte[r.nextInt(40)]; r.nextBytes(j); Wire.unlz4(j, j.length, out); }

        Wire.Joiner j = new Wire.Joiner(); byte[] b = new byte[21];
        b[20] = 'c'; check(j.push(5, 0, 2, 3, b, 21) == null, "1 of 3");
        b[20] = 'a'; check(j.push(5, 0, 0, 3, b, 21) == null && j.push(5, 0, 0, 3, b, 21) == null, "duplicate must not complete");
        b[20] = 'x'; check(j.push(4, 0, 1, 3, b, 21) == null, "old piece");
        b[20] = 'b'; check(new String(j.push(5, 0, 1, 3, b, 21)).equals("abc"), "join");
        byte[] s = Wire.status(7, 9, 3, (byte) 1, new int[]{1, 2});
        check(s.length == 26 && Wire.i32(s, 4) == 7 && Wire.i32(s, 22) == 2 && s[17] == 2, "status");
        byte[] q = {2, 0, 'a', 'b', 0, 0, 1, 0, 'c', 9, 0, 'd'};
        check(Wire.batched(q, 0, 12) == 2 && Wire.batched(q, 4, 12) == 0 && Wire.batched(q, 6, 12) == 1 && Wire.batched(q, 9, 12) == -1 && Wire.batched(q, 12, 12) == -1 && Wire.batched(q, 0, -1) == -1, "usb batch");
        Settings a1 = new Settings(), a2 = new Settings(); check(a1.flags() == 1, "default flags");
        a1.change(0, 0); a1.change(1, 1); a1.change(3, -1); check(a1.flags() == (1 | 1 << 1 | 1 << 3) && a1.volume() == .75f, "flags");
        a2.load(a1.save()); check(java.util.Arrays.equals(a1.pick, a2.pick), "saved settings");
        a2 = new Settings(); a2.load("9 x -1 2"); check(java.util.Arrays.equals(a2.pick, new int[]{0, 0, 0, 2, 1, 0, 0}), "junk settings");
        a2.load(""); System.out.println("wire format ok");
    }
}
