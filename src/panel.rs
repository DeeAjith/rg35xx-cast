//! The sharing menu on the console's own screen. It sits on a second display layer above the picture that is being
//! sent, in a spare part of the screen memory, so the TV or Mac never sees it.
use std::{fs, net::IpAddr, os::raw::{c_int, c_void}, process::Command, sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex}, thread, time::{Duration, Instant}};

const SCREEN: usize = W * H * 4;
const BRIGHT_FILE: &str = "/var/run/rgcast.brightness"; const VOLUME_FILE: &str = "/var/run/rgcast.volume"; // what to put back, also after a crash
const A: u16 = 304; const BACK: u16 = 305; const MENU: u16 = 312;
const HOLD: Duration = Duration::from_millis(900);

/// What the menu and the sender tell each other.
pub struct Shared { pub viewer: Mutex<Option<IpAddr>>, pub sound: AtomicBool, pub on: AtomicBool }
pub static SHARED: Shared = Shared { viewer: Mutex::new(None), sound: AtomicBool::new(true), on: AtomicBool::new(true) }; // on: answers viewers at all
const ON_FILE: &str = "/var/run/rgcast.on"; // there while sharing is on; "TV Share.sh" sends SIGUSR1 to switch
static SWITCH: AtomicBool = AtomicBool::new(false);
extern "C" fn on_switch(_: c_int) { SWITCH.store(true, Relaxed) }
fn share(on: bool) { SHARED.on.store(on, Relaxed); if on { fs::write(ON_FILE, "").ok(); } else { fs::remove_file(ON_FILE).ok(); } }
static QUIT: AtomicBool = AtomicBool::new(false);
extern "C" fn on_quit(_: c_int) { QUIT.store(true, Relaxed) }

#[derive(Clone, Copy, PartialEq, Debug)] pub enum View { Card, Off, Game }
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Sound { There, Both, Here }
impl Sound {
    fn next(self) -> Sound { match self { Sound::There => Sound::Both, Sound::Both => Sound::Here, Sound::Here => Sound::There } }
    fn label(self) -> &'static str { match self { Sound::There => "Stream only", Sound::Both => "Both", Sound::Here => "Console only" } }
}

// ---- drawing
use rgcast::pixels::*;

fn rows(who: Option<&str>, on: bool, sound: Sound) -> Vec<String> {
    match (who, on) {
        (Some(_), _) => vec!["Play".into(), "Display off".into(), "Show game here too".into(), format!("Sound:  {}", sound.label()), "Stop sharing".into()],
        (None, true) => vec!["Back to the game".into(), "Turn off TV Share".into()],
        (None, false) => vec!["Turn on TV Share".into(), "Back to the game".into()],
    }
}
pub fn draw(px: &mut [u32], menu: Option<usize>, who: Option<&str>, on: bool, sound: Sound) {
    px.fill(NIGHT);
    for (x, y) in [(40, 60), (120, 24), (590, 28), (560, 90), (28, 420), (606, 400)] { rect(px, x, y, 4, 4, 0xf5e6a8) }
    centre(px, 30, if menu.is_none() { "NOW STREAMING" } else if who.is_some() { "SCREEN SHARING" } else { "TV SHARE" }, 3, WHITE);
    centre(px, 84, &match who { Some(w) => format!("Connected to {w}"), None => if on { "On: waiting for your TV or Mac" } else { "Off" }.into() }, 1, DIM);
    let Some(sel) = menu else {
        rect(px, 170, 150, 300, 176, EDGE); rect(px, 176, 156, 288, 164, 0x4cc8dc); rect(px, 176, 270, 288, 50, 0x58b070); // a small TV
        rect(px, 250, 234, 28, 36, GOLD); rect(px, 360, 214, 40, 56, 0x3a8a58); rect(px, 230, 326, 24, 18, EDGE); rect(px, 386, 326, 24, 18, EDGE);
        centre(px, 372, &format!("Sound: {}", sound.label()), 2, GOLD);
        centre(px, 428, "Hold MENU for options", 2, DIM); return
    };
    let list = rows(who, on, sound);
    rect(px, 40, 112, 560, list.len() * 55 + 25, EDGE); rect(px, 46, 118, 548, list.len() * 55 + 13, BOX);
    for (i, t) in list.iter().enumerate() {
        let y = 126 + i * 55; let on = i == sel;
        if on { rect(px, 54, y, 532, 50, GOLD) }
        text(px, 74, y + 9, t, 2, if on { NIGHT } else { WHITE });
    }
    if who.is_none() { for (i, t) in if on { ["Now open RG35XX Cast", "on your TV or Mac"] } else { ["See this console", "on your TV or Mac"] }.iter().enumerate() { centre(px, 300 + i * 40, t, 2, GOLD) } }
    centre(px, 428, if who.is_some() { "A: choose     B: play" } else { "A: choose     B: back" }, 2, DIM);
}

// ---- the display layer (checked against what the driver itself reports before anything is written)
struct Layer { disp: c_int, conf: [u64; 23], mem: *mut u32 }
unsafe impl Send for Layer {}
impl Layer {
    fn get<T: Copy>(&self, at: usize) -> T { assert!(at + size_of::<T>() <= 184); unsafe { (self.conf.as_ptr() as *const u8).add(at).cast::<T>().read_unaligned() } }
    fn put<T: Copy>(&mut self, at: usize, v: T) { assert!(at + size_of::<T>() <= 184); unsafe { (self.conf.as_mut_ptr() as *mut u8).add(at).cast::<T>().write_unaligned(v) } }
    fn io(&mut self, cmd: u64, a: u64, b: u64, c: u64) -> c_int { let v = [a, b, c, 0u64]; unsafe { libc::ioctl(self.disp, cmd as _, v.as_ptr()) } }
    fn open() -> Option<Layer> {
        unsafe {
            let (disp, fb) = (libc::open(c"/dev/disp".as_ptr(), libc::O_RDWR), libc::open(c"/dev/fb0".as_ptr(), libc::O_RDWR));
            if disp < 0 || fb < 0 { return None }
            let mut fix = [0u8; 80]; if libc::ioctl(fb, 0x4602 as _, fix.as_mut_ptr()) != 0 { return None }
            let (start, len) = (u64::from_le_bytes(fix[16..24].try_into().unwrap()), u32::from_le_bytes(fix[24..28].try_into().unwrap()) as usize);
            let mut l = Layer { disp, conf: [0; 23], mem: std::ptr::null_mut() };
            l.put(172, 1u32); let p = l.conf.as_mut_ptr() as u64;
            if l.io(0x48, 0, p, 1) != 0 || l.get::<u64>(32) != start || l.get::<u32>(56) != W as u32 || l.get::<u8>(168) != 1 || l.get::<i32>(16) != W as i32 || l.get::<i32>(20) != H as i32 || len < SCREEN * 4 { return None }
            let at = len / SCREEN * SCREEN - SCREEN; // the last whole screen in the memory: games use the first two or three
            let m = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fb, 0); if m == libc::MAP_FAILED { return None }
            l.mem = (m as *mut u8).add(at) as *mut u32;
            l.put(32, start + at as u64); for i in 0..3 { l.put(56 + i * 8, W as u32); l.put(60 + i * 8, H as u32) }
            for (i, v) in [0u64, 0, (W as u64) << 32, (H as u64) << 32].into_iter().enumerate() { l.put(120 + i * 8, v) }
            l.put(4, 1u8); l.put(176, 1u32); Some(l)
        }
    }
    fn show(&mut self, on: bool) { self.put(168, on as u8); let p = self.conf.as_mut_ptr() as u64; self.io(0x47, 0, p, 1); }
    fn paint(&mut self, px: &[u32]) { assert!(px.len() == W * H); unsafe { std::ptr::copy_nonoverlapping(px.as_ptr(), self.mem, W * H) } }
    fn light(&mut self, on: bool) {
        let now = self.io(0x103, 0, 0, 0);
        if !on { if now > 0 { fs::write(BRIGHT_FILE, now.to_string()).ok(); self.io(0x102, 0, 0, 0); } }
        else if let Some(v) = fs::read_to_string(BRIGHT_FILE).ok().and_then(|s| s.trim().parse::<u64>().ok()) { if now <= 0 { self.io(0x102, 0, v.clamp(1, 255), 0); } fs::remove_file(BRIGHT_FILE).ok(); }
    }
}

// ---- the console's own loudspeaker (the shared sound is taken before this volume)
fn pactl(a: &[&str]) -> String { Command::new("pactl").args(a).env("XDG_RUNTIME_DIR", "/var/run").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default() }
fn volume() -> Option<u32> { pactl(&["get-sink-volume", "@DEFAULT_SINK@"]).split('%').next()?.split_whitespace().last()?.parse().ok() }
fn speaker(on: bool) {
    let now = volume().unwrap_or(0);
    if !on { if now > 0 { fs::write(VOLUME_FILE, now.to_string()).ok(); pactl(&["set-sink-volume", "@DEFAULT_SINK@", "0%"]); } }
    else if let Some(v) = fs::read_to_string(VOLUME_FILE).ok().and_then(|s| s.trim().parse::<u32>().ok()) { if now == 0 { pactl(&["set-sink-volume", "@DEFAULT_SINK@", &format!("{}%", v.min(100))]); } fs::remove_file(VOLUME_FILE).ok(); }
}

// ---- buttons
struct Pad { fd: c_int, down: Vec<u16>, grabbed: bool }
impl Pad {
    fn open() -> Option<Pad> {
        // RGCAST_PAD: a pipe with made-up button presses, for trying the menu without touching the game
        if let Some(p) = std::env::var("RGCAST_PAD").ok().and_then(|p| std::ffi::CString::new(p).ok()) { let fd = unsafe { libc::open(p.as_ptr(), libc::O_RDWR | libc::O_NONBLOCK) }; return (fd >= 0).then(|| Pad { fd, down: vec![], grabbed: false }) }
        let list = fs::read_to_string("/proc/bus/input/devices").ok()?;
        let ev = list.split("\n\n").find(|d| d.contains("Controller") && d.contains("js0"))?.split_whitespace().find(|w| w.starts_with("event"))?.to_string();
        let fd = unsafe { libc::open(std::ffi::CString::new(format!("/dev/input/{ev}")).ok()?.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK) };
        (fd >= 0).then(|| Pad { fd, down: vec![], grabbed: false })
    }
    /// Waits up to 100 ms. Returns buttons pressed; up and down come as 1 and 2, left and right as 3.
    fn read(&mut self) -> Vec<u16> {
        let mut out = vec![]; let mut p = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 }; let mut e = [0u8; 24];
        if unsafe { libc::poll(&mut p, 1, 100) } <= 0 { return out }
        if p.revents & libc::POLLIN == 0 { thread::sleep(Duration::from_millis(100)); return out }
        while unsafe { libc::read(self.fd, e.as_mut_ptr() as *mut c_void, 24) } == 24 {
            let (t, c, v) = (u16::from_le_bytes([e[16], e[17]]), u16::from_le_bytes([e[18], e[19]]), i32::from_le_bytes(e[20..24].try_into().unwrap()));
            match (t, c, v) {
                (0, 3, _) => self.down.clear(), // events were dropped
                (1, _, 0) | (3, 16 | 17, 0) => self.down.retain(|&d| d != c),
                (1, _, 1) => { self.down.push(c); out.push(c) }
                (3, 16 | 17, _) => { self.down.retain(|&d| d != c); self.down.push(c); out.push(if c == 16 { 3 } else if v < 0 { 1 } else { 2 }) }
                _ => {}
            }
        }
        out
    }
    /// While grabbed, the game does not get the buttons.
    fn grab(&mut self, on: bool) { if on != self.grabbed && unsafe { libc::ioctl(self.fd, 0x4004_4590u32 as _, on as c_int) } == 0 { self.grabbed = on } }
}

pub fn start() {
    let (Some(mut lay), Some(mut pad)) = (Layer::open(), Pad::open()) else { eprintln!("no sharing menu on this console"); return };
    unsafe { libc::signal(libc::SIGTERM, on_quit as *const () as libc::sighandler_t); libc::signal(libc::SIGINT, on_quit as *const () as libc::sighandler_t); }
    unsafe { libc::signal(libc::SIGUSR1, on_switch as *const () as libc::sighandler_t); }
    share(false); lay.show(false); lay.light(true); speaker(true); // sharing waits to be turned on; also tidies up after a crash
    thread::spawn(move || {
        let mut px = vec![0u32; W * H];
        let (mut view, mut sound, mut sel, mut open, mut want) = (View::Card, Sound::Both, 0usize, false, false);
        let mut on: Option<IpAddr> = None; let mut last: Option<(IpAddr, Instant)> = None; let mut away: Option<Instant> = None; let mut held: Option<Instant> = None;
        loop {
            let keys = pad.read(); let mut fresh = false;
            if SWITCH.swap(false, Relaxed) { share(!SHARED.on.load(Relaxed)) }
            let quit = QUIT.load(Relaxed); let sharing = SHARED.on.load(Relaxed) && !quit;
            let now = if sharing { *SHARED.viewer.lock().unwrap() } else { None };
            // somebody connected, or left (a short Wi-Fi hiccup does not count)
            match (on, now) {
                (None, Some(v)) => {
                    let back = last.is_some_and(|(l, t)| l == v && t.elapsed() < Duration::from_secs(30));
                    if !back { view = View::Card; want = !open; sound = if volume() == Some(0) { Sound::There } else { Sound::Both } }
                    sel = 0; apply(sound); on = now; fresh = true;
                }
                (Some(_), Some(_)) => { if on != now { fresh = true } on = now; away = None }
                (Some(v), None) => if !sharing || away.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(4) {
                    lay.show(false); lay.light(true); speaker(true); pad.grab(false); (on, away, open, want, held) = (None, None, false, false, None);
                    last = sharing.then(|| (v, Instant::now()));
                },
                _ => {}
            }
            if quit { lay.show(false); lay.light(true); fs::remove_file(ON_FILE).ok(); std::process::exit(0) }
            // hold MENU alone to open; the buttons change hands only while none is pressed, so none gets stuck in the game
            if !open {
                if pad.down == [MENU] { if held.get_or_insert_with(Instant::now).elapsed() > HOLD { want = true; sel = 0 } }
                else { if held.is_some() && !pad.down.is_empty() { want = false } held = None } // MENU + another button is somebody else's shortcut
            }
            if want && !open && pad.down.is_empty() { pad.grab(true); open = true; want = false; fresh = true }
            else if open {
                for k in keys {
                    let mut leave = false; let who = on.map(|w| w.to_string()); let n = rows(who.as_deref(), sharing, sound).len();
                    match (k, on.is_some()) {
                        (1, _) => sel = (sel + n - 1) % n, (2, _) => sel = (sel + 1) % n,
                        (BACK, _) => leave = true,
                        (3, true) if sel == 3 => { sound = sound.next(); apply(sound) }
                        (A, true) => match sel {
                            0 => { view = View::Card; leave = true } 1 => { view = View::Off; leave = true } 2 => { view = View::Game; leave = true }
                            3 => { sound = sound.next(); apply(sound) }
                            _ => { share(false); view = View::Game; leave = true }
                        },
                        (A, false) => if sharing == (sel == 1) { share(!sharing); sel = 0; leave = sharing } else { leave = true },
                        _ => {}
                    }
                    fresh = true; if leave || !sharing { open = !leave; break }
                }
            }
            if !open && pad.grabbed && pad.down.is_empty() { pad.grab(false) }
            let dark = on.is_some() && view == View::Off && !open;
            if dark { lay.light(false) } // the system lights it again after dimming
            if fresh {
                let who = on.map(|w| w.to_string());
                if dark { px.fill(0) } else { draw(&mut px, open.then_some(sel), who.as_deref(), SHARED.on.load(Relaxed), sound) }
                lay.paint(&px); lay.show(open || on.is_some() && view != View::Game); lay.light(!dark);
            }
        }
    });
}
fn apply(s: Sound) { speaker(s != Sound::There); SHARED.sound.store(s != Sound::Here, Relaxed) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_draws_and_fits() {
        let mut px = vec![0u32; W * H]; let mut seen = vec![];
        for (n, (m, w, on)) in [(None, Some("192.168.100.100"), true), (Some(3), Some("192.168.100.100"), true), (Some(0), None, false), (Some(0), None, true)].into_iter().enumerate() {
            draw(&mut px, m, w, on, Sound::Here); assert!(!seen.contains(&px)); seen.push(px.clone());
            if let Ok(d) = std::env::var("PANEL_OUT") { let mut o = format!("P6 {W} {H} 255\n").into_bytes(); for p in &px { o.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]) } fs::write(format!("{d}/panel{n}.ppm"), o).unwrap() }
        }
        for s in ["Show game here too", "Sound:  Console only", "A: choose     B: play"] { assert!(width(s, 2) < 520, "{s} {}", width(s, 2)) }
        assert_eq!(Sound::Both.next().next().next(), Sound::Both);
    }
}
