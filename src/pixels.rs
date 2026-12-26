//! Pixel drawing on a 640x480 picture, shared by the console's menu and the viewer's own screens.
pub const W: usize = 640; pub const H: usize = 480;
static FONT: &[u8] = include_bytes!("../assets/font.bin"); // height, 95 widths, then one u32 of pixels per column (made from the Pixelpop theme font)
pub const NIGHT: u32 = 0x140e32; pub const BOX: u32 = 0x1e1648; pub const EDGE: u32 = 0x6a48c0; pub const GOLD: u32 = 0xf7cf5f; pub const WHITE: u32 = 0xffffff; pub const DIM: u32 = 0x9a8cc8;
pub fn rect(px: &mut [u32], x: usize, y: usize, w: usize, h: usize, c: u32) { for r in y..(y + h).min(H) { px[r * W + x.min(W)..r * W + (x + w).min(W)].fill(c) } }
pub fn width(s: &str, k: usize) -> usize { s.bytes().filter(|c| (32..127).contains(c)).map(|c| FONT[1 + c as usize - 32] as usize * k).sum() }
pub fn text(px: &mut [u32], mut x: usize, y: usize, s: &str, k: usize, c: u32) {
    for ch in s.bytes().filter(|c| (32..127).contains(c)).map(|c| c as usize - 32) {
        let start: usize = FONT[1..1 + ch].iter().map(|&w| w as usize).sum(); let w = FONT[1 + ch] as usize;
        for i in 0..w {
            let o = 96 + (start + i) * 4; let bits = u32::from_le_bytes(FONT[o..o + 4].try_into().unwrap());
            for r in 0..FONT[0] as usize { if bits >> r & 1 == 1 { rect(px, x + i * k, y + r * k, k, k, c) } }
        }
        x += w * k;
    }
}
pub fn centre(px: &mut [u32], y: usize, s: &str, k: usize, c: u32) { text(px, W.saturating_sub(width(s, k)) / 2, y, s, k, c) }

/// What the viewer shows until the console answers.
pub fn waiting(lost: bool) -> Vec<u32> {
    let mut px = vec![NIGHT; W * H]; let p = &mut px[..];
    for (x, y) in [(40, 60), (120, 24), (590, 28), (560, 90), (28, 420), (606, 400)] { rect(p, x, y, 4, 4, 0xf5e6a8) }
    centre(p, 40, if lost { "CONNECTION LOST" } else { "SEARCHING..." }, 3, WHITE);
    rect(p, 40, 116, 560, 232, EDGE); rect(p, 46, 122, 548, 220, BOX);
    for (i, (n, t)) in [("1", "Hold MENU, let go"), ("2", "Pick Turn on TV Share"), ("3", "Close it on the TV")].iter().enumerate() {
        text(p, 70, 150 + i * 66, n, 2, GOLD); text(p, 110, 150 + i * 66, t, 2, WHITE);
    }
    centre(p, 372, "Same Wi-Fi for both", 2, DIM);
    centre(p, 428, "S: settings   F: full screen   M: sound   Q: quit", 1, DIM);
    px
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn waiting_texts_fit() {
        for t in ["SEARCHING...", "CONNECTION LOST"] { assert!(width(t, 3) <= W, "{t}") }
        for t in ["Hold MENU, let go", "Pick Turn on TV Share", "Close it on the TV"] { assert!(110 + width(t, 2) <= 590, "{t} {}", width(t, 2)) }
        assert!(width("Same Wi-Fi for both", 2) <= W);
    }
}
