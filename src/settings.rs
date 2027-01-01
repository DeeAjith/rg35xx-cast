//! The viewer's settings: which rows there are, what they mean, and how the menu looks.
use crate::{pixels::*, Opts};
pub const ROWS: [(&str, &[&str]); 7] = [
    ("Quality", &["Auto", "Best", "Good", "Low data"]), ("Resolution", &["Full", "Half"]), ("Frame rate", &["60", "30"]),
    ("Volume", &["Off", "25%", "50%", "75%", "100%"]), ("Sound delay", &["Short", "Normal", "Long"]), ("Picture", &["Fit", "Exact", "Stretch"]), ("Connection", &["USB", "Wi-Fi"]),
];
pub const EXTRA: [&str; 2] = ["Full screen", "Close"]; // rows that do something instead of holding a value
const VOLUME: usize = 3;
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings { pick: [u8; ROWS.len()], loud: u8 }
impl Default for Settings { fn default() -> Self { Settings { pick: [0, 0, 0, 4, 1, 0, 0], loud: 4 } } }
impl Settings {
    pub fn opts(&self) -> Opts { Opts { quality: self.pick[0], half: self.pick[1] == 1, slow: self.pick[2] == 1 } }
    pub fn volume(&self) -> f32 { self.pick[VOLUME] as f32 / 4.0 }
    pub fn delay_ms(&self) -> usize { [20, 35, 80][self.pick[4] as usize] }
    pub fn size(&self) -> u8 { self.pick[5] }
    pub fn wifi(&self) -> bool { self.pick[6] == 1 }
    pub fn mute(&mut self) { let v = &mut self.pick[VOLUME]; if *v > 0 { self.loud = *v; *v = 0 } else { *v = self.loud } }
    /// Left and right stop at the ends; `None` goes to the next choice and round again.
    pub fn change(&mut self, row: usize, right: Option<bool>) {
        let (Some(v), Some(r)) = (self.pick.get_mut(row), ROWS.get(row)) else { return }; let n = r.1.len() as u8;
        *v = match right { Some(true) => (*v + 1).min(n - 1), Some(false) => v.saturating_sub(1), None => (*v + 1) % n };
    }
    pub fn save(&self) -> String { self.pick.map(|v| v.to_string()).join(" ") }
    pub fn load(s: &str) -> Settings {
        let mut o = Settings::default();
        for ((v, r), t) in o.pick.iter_mut().zip(ROWS).zip(s.split_whitespace()) { if let Some(n) = t.parse::<u8>().ok().filter(|&n| (n as usize) < r.1.len()) { *v = n } }
        o
    }
}

const TOP: usize = 70; const STEP: usize = 37;
/// Which row is at this spot of the 640x480 menu.
pub fn row_at(x: usize, y: usize) -> Option<usize> { ((48..592).contains(&x) && y >= TOP).then(|| (y - TOP) / STEP).filter(|&r| r < ROWS.len() + EXTRA.len()) }
/// Draws the menu over `px`, which holds the picture behind it.
pub fn draw(px: &mut [u32], s: &Settings, sel: usize, numbers: &str) {
    for p in px.iter_mut() { *p = (*p >> 2) & 0x3f3f3f }
    centre(px, 24, "SETTINGS", 3, WHITE);
    let n = ROWS.len() + EXTRA.len(); rect(px, 40, TOP - 10, 560, n * STEP + 20, EDGE); rect(px, 46, TOP - 4, 548, n * STEP + 8, BOX);
    for i in 0..n {
        let (y, on) = (TOP + i * STEP, i == sel); let c = if on { NIGHT } else { WHITE };
        if on { rect(px, 52, y, 536, STEP - 2, GOLD) }
        if let Some((name, all)) = ROWS.get(i) {
            let v = s.pick[i] as usize; let t = format!("{}{}{}", if on && v > 0 { "< " } else { "" }, all[v], if on && v + 1 < all.len() { " >" } else { "" });
            text(px, 66, y + 3, name, 2, c); text(px, 574 - width(&t, 2), y + 3, &t, 2, if on { NIGHT } else { GOLD });
        } else { text(px, 66, y + 3, EXTRA[i - ROWS.len()], 2, c) }
    }
    centre(px, 424, numbers, 1, WHITE); centre(px, 450, "Arrows or mouse: change     S: close     M: mute     Q: quit", 1, DIM);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn saved_settings_come_back_and_junk_is_ignored() {
        let mut s = Settings::default(); s.change(0, None); s.change(1, Some(true)); s.change(3, Some(false)); s.change(5, Some(true)); s.change(6, None); assert!(s.wifi());
        assert_eq!(Settings::load(&s.save()).pick, s.pick); assert_eq!(s.opts(), Opts { quality: 1, half: true, slow: false }); assert_eq!(s.volume(), 0.75);
        assert_eq!(Settings::load("9 x -1 2"), { let mut d = Settings::default(); d.pick[3] = 2; d });
        assert_eq!(Settings::load(""), Settings::default());
        for _ in 0..9 { s.change(3, Some(false)) } assert_eq!(s.volume(), 0.0); s.mute(); assert_eq!(s.volume(), 1.0); s.change(99, None);
    }
    #[test] fn rows_fit_and_clicks_find_them() {
        for (n, all) in ROWS { for v in all { assert!(66 + width(n, 2) + 20 + width(&format!("< {v} >"), 2) <= 574, "{n} {v}") } }
        assert_eq!((row_at(300, TOP), row_at(300, TOP + STEP * 7 + 5), row_at(300, TOP + STEP * 9), row_at(10, 200), row_at(300, 20)), (Some(0), Some(7), None, None, None));
    }
}
