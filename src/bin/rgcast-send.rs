//! Runs on the console: sends the screen and sound straight to one viewer over UDP. View only.
//! Usage: rgcast-send [--port N] | --test [--drop PERCENT] (moving test picture, for trying the viewer without a console)
use rgcast::*;
#[path = "../panel.rs"]
mod panel;
use panel::SHARED;
use std::{ffi::{c_int, c_ulong, c_void, CStr}, io::Read, net::{SocketAddr, UdpSocket}, process::{Command, Stdio}, sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc, Mutex}, thread, time::{Duration, Instant}};

const FPS: u32 = 60;
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);
const EXACT: usize = 4 * CHUNK; // a changed band that squeezes under this goes out pixel-exact, otherwise as JPEG
const EXACT_STILL: usize = 40 * CHUNK; // once a band stops changing, JPEG is replaced by exact pixels up to this size
const THREADS: usize = 3;

type Compress = unsafe extern "C" fn(*mut c_void, *const u8, c_int, c_int, c_int, c_int, *mut *mut u8, *mut c_ulong, c_int, c_int, c_int) -> c_int;
/// The system's libturbojpeg (NEON-accelerated), loaded at run time.
struct Turbo { h: *mut c_void, compress: Compress, buf: Vec<u8> }
unsafe impl Send for Turbo {}
impl Turbo {
    fn new(w: usize) -> Option<Turbo> {
        unsafe {
            let lib = [c"libturbojpeg.so.0", c"libturbojpeg.so", c"/opt/homebrew/lib/libturbojpeg.dylib"].iter().map(|n: &&CStr| libc::dlopen(n.as_ptr(), libc::RTLD_NOW)).find(|l| !l.is_null())?;
            let (i, c) = (libc::dlsym(lib, c"tjInitCompress".as_ptr()), libc::dlsym(lib, c"tjCompress2".as_ptr()));
            if i.is_null() || c.is_null() { return None }
            let h = std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> *mut c_void>(i)();
            (!h.is_null()).then(|| Turbo { h, compress: std::mem::transmute::<*mut c_void, Compress>(c), buf: vec![0; (w + 32) * (BAND + 32) * 6 + 4096] })
        }
    }
    fn encode(&mut self, px: &[u8], w: usize, h: usize, pitch: usize, quality: i32) -> Option<Vec<u8>> {
        assert!(px.len() >= pitch * h);
        let (mut p, mut n) = (self.buf.as_mut_ptr(), self.buf.len() as c_ulong);
        // 3 = BGRX, 1 = 4:2:2 colour, 1024 = never grow our buffer, 2048 = fast DCT
        let r = unsafe { (self.compress)(self.h, px.as_ptr(), w as c_int, pitch as c_int, h as c_int, 3, &mut p, &mut n, 1, quality, 1024 | 2048) };
        (r == 0).then(|| self.buf[..n as usize].to_vec())
    }
}

enum Source { Fb { fd: c_int, vsync: bool }, Test { t: u32 } }
struct Screen { src: Source, w: usize, h: usize, pitch: usize }
impl Screen {
    fn open(test: bool) -> Result<Screen, String> {
        if test { return Ok(Screen { src: Source::Test { t: 0 }, w: 640, h: 480, pitch: 2560 }) }
        let fd = unsafe { libc::open(c"/dev/fb0".as_ptr(), libc::O_RDONLY) };
        if fd < 0 { return Err("cannot open /dev/fb0".into()) }
        let v = Self::info(fd);
        if v[6] != 32 { return Err(format!("unsupported screen depth {}", v[6])) }
        let pitch = std::fs::read_to_string("/sys/class/graphics/fb0/stride").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(v[0] as usize * 4);
        if v[1] as usize > BAND * MAX_BANDS { return Err("screen too tall".into()) }
        Ok(Screen { src: Source::Fb { fd, vsync: true }, w: v[0] as usize, h: v[1] as usize, pitch })
    }
    fn info(fd: c_int) -> [u32; 40] { let mut v = [0u32; 40]; unsafe { libc::ioctl(fd, 0x4600 as _, v.as_mut_ptr()) }; v } // FBIOGET_VSCREENINFO
    /// Sleeps until just after the console showed a new picture (or until `due` where the driver has no such signal).
    fn wait(&mut self, due: Instant) {
        if let Source::Fb { fd, vsync } = &mut self.src {
            if *vsync {
                let (z, t) = (0u32, Instant::now()); // FBIO_WAITFORVSYNC
                *vsync = unsafe { libc::ioctl(*fd, 0x4004_4620u32 as _, &z) } == 0;
                if *vsync && t.elapsed() > Duration::from_micros(300) { return }
            }
        }
        thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    fn grab(&mut self, out: &mut [u8]) {
        match &mut self.src {
            Source::Fb { fd, .. } => unsafe {
                let y = Self::info(*fd)[5] as usize; // which of the two buffers is on screen
                libc::pread(*fd, out.as_mut_ptr() as *mut c_void, out.len(), (y * self.pitch) as libc::off_t);
            },
            Source::Test { t } => {
                *t += 1;
                for y in 0..self.h { for x in 0..self.w {
                    let (t, i) = (*t as usize, y * self.pitch + x * 4);
                    let c = if y < 160 { if (x / 16 + y / 16 + t / 8) % 2 == 0 { [90, 40, 120] } else { [30, 200, 250] } }      // simple scrolling pattern
                        else if y < 320 { let n = (x * 7919 + y * 104729 + (x * y) / 7 + t * 5) as u8; [n, (x / 3) as u8, (y + t) as u8] }   // busy, like a 3D game
                        else { [60, 30, (y / 2) as u8] };                                                                         // still
                    out[i..i + 3].copy_from_slice(&c); out[i + 3] = 0;
                } }
            }
        }
    }
}

struct Viewer { addr: SocketAddr, seen: Instant, have: Vec<u32>, audio: bool, opts: Opts }
/// Highest and lowest JPEG quality, and how many bytes a changed band may take to go out pixel-exact.
fn limits(o: Opts) -> (i32, i32, usize) { match o.quality { 1 => (95, 80, 10 * CHUNK), 2 => (70, 45, EXACT), 3 => (45, 30, 2 * CHUNK), _ => (85, 45, EXACT) } }
/// Half size: every pixel is the average of four.
fn halve(from: &[u8], pitch: usize, w: usize, h: usize, to: &mut [u8]) {
    for y in 0..h {
        let (a, b) = (&from[y * 2 * pitch..][..w * 8], &from[(y * 2 + 1) * pitch..][..w * 8]);
        for (o, (a, b)) in to[y * w * 4..][..w * 4].chunks_exact_mut(4).zip(a.chunks_exact(8).zip(b.chunks_exact(8))) { for c in 0..4 { o[c] = ((a[c] as u16 + a[c + 4] as u16 + b[c] as u16 + b[c + 4] as u16) / 4) as u8 } }
    }
}
struct Rate { quality: i32, skip: u32, sent0: u32, recv0: u32, at: Instant, rtt: f32 }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let val = |n: &str| a.iter().position(|x| x == n).and_then(|i| a.get(i + 1)?.parse::<u32>().ok());
    let (test, drop) = (a.iter().any(|x| x == "--test"), val("--drop").unwrap_or(0));
    let mut screen = Screen::open(test).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
    let sock = UdpSocket::bind(("0.0.0.0", val("--port").unwrap_or(PORT as u32) as u16)).unwrap_or_else(|e| { eprintln!("port in use? {e}"); std::process::exit(1) });
    let full = (screen.w, screen.h, screen.pitch);
    let ((mut w, mut h, mut pitch), mut opts, mut raw) = (full, Opts::default(), vec![0u8; full.2 * full.1]);
    let mut bands = h.div_ceil(BAND);
    let mut session = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() | 1;
    let mut tj: Vec<Turbo> = (0..THREADS).filter_map(|_| Turbo::new(w)).collect();
    if tj.len() < THREADS { eprintln!("libturbojpeg not found"); std::process::exit(1) }
    println!("rgcast {w}x{h} on udp port {}", sock.local_addr().unwrap().port());

    if !test { panel::start() }
    let start = Instant::now();
    let ms = || start.elapsed().as_millis() as u32;
    let target: Arc<Mutex<Option<SocketAddr>>> = Default::default(); // who gets the sound
    let quit = Arc::new(AtomicBool::new(false));
    { let (s, t, q) = (sock.try_clone().unwrap(), target.clone(), quit.clone()); thread::spawn(move || sound(s, t, q, test)); }

    let (mut now, mut old) = (vec![0u8; pitch * h], vec![0u8; pitch * h]);
    let (mut ver, mut at, mut changed, mut exact) = (vec![0u32; bands], vec![start; bands], vec![start; bands], vec![false; bands]);
    let (mut viewer, mut renew): (Option<Viewer>, bool) = (None, false);
    let mut rate = Rate { quality: 80, skip: 1, sent0: 0, recv0: 0, at: start, rtt: 20.0 };
    let (mut counter, mut sent, mut lost_seed, mut tick, mut info_at) = (0u32, 0u32, 1u32, 0u32, start);
    let mut due = Instant::now();
    let (mut pkt, mut inbuf) = (Vec::with_capacity(1500), [0u8; 1500]);
    let mut stats = (Instant::now(), 0u32, 0usize, 0f32);

    loop {
        // 1. listen to the viewer (sleep here while nobody watches)
        sock.set_nonblocking(viewer.is_some()).ok();
        if viewer.is_none() { sock.set_read_timeout(Some(Duration::from_secs(5))).ok(); }
        while let Ok((n, from)) = sock.recv_from(&mut inbuf) {
            let Some(s) = Status::decode(&inbuf[..n]) else { continue };
            if !local(&from) { continue }
            if !SHARED.on.load(Relaxed) { viewer = None; break }
            let fresh = viewer.as_ref().is_none_or(|v| v.addr != from);
            if fresh && viewer.as_ref().is_some_and(|v| v.seen.elapsed() < Duration::from_secs(2)) { continue } // ponytail: one viewer at a time
            if fresh { rate = Rate { quality: 80, skip: 1, sent0: sent, recv0: s.received, at: Instant::now(), rtt: 20.0 }; info_at = start; renew = true; println!("viewer {from}"); }
            let mine = s.session == session;
            if mine && s.echo > 0 { let r = ms().saturating_sub(s.echo) as f32; if r < 2000.0 { rate.rtt += (r - rate.rtt) * 0.1 } }
            // 2. adapt: lower quality, then frame rate, while packets go missing; recover slowly
            if mine && rate.at.elapsed() > Duration::from_millis(400) {
                let (ds, dr) = (sent.wrapping_sub(rate.sent0), s.received.wrapping_sub(rate.recv0));
                if ds > 40 {
                    let loss = 1.0 - (dr as f32 / ds as f32).min(1.0); stats.3 = loss;
                    let ((top, low, _), skip) = (limits(opts), 1 + opts.slow as u32);
                    if loss > 0.12 { if rate.quality > low { rate.quality = (rate.quality - 10).max(low) } else { rate.skip = skip * 2 } }
                    else if loss < 0.04 { if rate.skip > skip { rate.skip = skip } else { rate.quality = (rate.quality + 2).min(top) } }
                }
                (rate.sent0, rate.recv0, rate.at) = (sent, s.received, Instant::now());
            }
            viewer = Some(Viewer { addr: from, seen: Instant::now(), have: if mine && s.have.len() == bands { s.have } else { vec![0; bands] }, audio: s.audio, opts: s.opts });
            if fresh { break }
        }
        if viewer.as_ref().is_some_and(|v| v.seen.elapsed() > Duration::from_secs(2)) { println!("viewer left"); viewer = None }
        *SHARED.viewer.lock().unwrap() = viewer.as_ref().map(|v| v.addr.ip());
        *target.lock().unwrap() = viewer.as_ref().filter(|v| v.audio && SHARED.sound.load(Relaxed)).map(|v| v.addr);
        let Some(v) = &viewer else { due = Instant::now(); continue };

        if v.opts != opts || renew { // the viewer changed its settings
            if v.opts.half != opts.half { // a new size is a new session: both sides start over
                (w, h, pitch) = if v.opts.half { (full.0 / 2, full.1 / 2, full.0 / 2 * 4) } else { full };
                bands = h.div_ceil(BAND); session = session.wrapping_add(2); info_at = start;
                (now, old) = (vec![0; pitch * h], vec![0; pitch * h]); (ver, at, changed, exact) = (vec![0; bands], vec![start; bands], vec![start; bands], vec![false; bands]);
            }
            (opts, renew) = (v.opts, false); let (top, low, _) = limits(opts); rate.quality = if opts.quality == 0 { rate.quality.clamp(low, top) } else { top }; rate.skip = 1 + opts.slow as u32;
        }

        // 3. grab, and find the bands that changed
        due = (due + FRAME).max(Instant::now());
        screen.wait(due);
        tick += 1;
        if tick % rate.skip != 0 { continue }
        if info_at == start || info_at.elapsed() > Duration::from_millis(500) {
            let mut p = vec![INFO]; for x in [session, w as u32, h as u32] { p.extend(x.to_le_bytes()) }
            sock.send_to(&p, v.addr).ok(); info_at = Instant::now();
        }
        if opts.half { screen.grab(&mut raw); halve(&raw, full.2, w, h, &mut now) } else { screen.grab(&mut now) }
        counter += 1;
        let t = Instant::now();
        let retry = Duration::from_millis((rate.rtt * 1.5) as u64 + 15);
        let mut refine = true;
        let mut jobs: Vec<(usize, bool)> = vec![];
        for b in 0..bands {
            let r = b * BAND * pitch..((b + 1) * BAND).min(h) * pitch;
            if ver[b] == 0 || now[r.clone()] != old[r] { ver[b] = counter; at[b] = t; changed[b] = t; exact[b] = false; jobs.push((b, false)) }
            else if v.have[b] != ver[b] && t - at[b] > retry { at[b] = t; jobs.push((b, exact[b])) } // lost: send again
            else if !exact[b] && refine && t - changed[b] > Duration::from_millis(200) { ver[b] = counter; at[b] = t; exact[b] = true; refine = false; jobs.push((b, true)) } // still: sharpen
        }
        // 4. compress side by side, send as soon as all are ready
        let (px, q, small) = (&now, rate.quality, limits(opts).2);
        let mut done: Vec<(usize, u8, Vec<u8>)> = thread::scope(|s| {
            let hs: Vec<_> = tj.iter_mut().enumerate().filter(|(k, _)| *k < jobs.len()).map(|(k, tj)| { let jobs = &jobs; s.spawn(move || jobs.iter().skip(k).step_by(THREADS).filter_map(|&(b, still)| {
                let bh = BAND.min(h - b * BAND);
                let d = &px[b * BAND * pitch..(b * BAND + bh) * pitch];
                let z = lz4_flex::block::compress(d);
                if z.len() <= if still { EXACT_STILL } else { small } { return Some((b, LZ4, z)) }
                Some((b, JPEG, tj.encode(d, w, bh, pitch, if still { 95 } else { q })?))
            }).collect::<Vec<_>>()) }).collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        done.sort_by_key(|d| d.0);
        let last = done.len().saturating_sub(1);
        for (i, (b, codec, data)) in done.iter().enumerate() {
            if *codec == LZ4 { exact[*b] = true }
            let n = data.len().div_ceil(CHUNK);
            for (f, c) in data.chunks(CHUNK).enumerate() {
                sent = sent.wrapping_add(1);
                Piece { codec: *codec, band: *b as u8, frag: f as u8, frags: n as u8, last: i == last && f == n - 1, session: session as u16, version: ver[*b], stamp: ms(), sent }.encode(&mut pkt);
                pkt.extend(c); stats.2 += pkt.len();
                lost_seed = lost_seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if drop > 0 && (lost_seed >> 16) % 100 < drop { continue }
                sock.send_to(&pkt, v.addr).ok(); // a full queue drops it; the retry above covers that
            }
        }
        std::mem::swap(&mut now, &mut old);
        stats.1 += 1;
        if stats.0.elapsed() > Duration::from_secs(5) {
            println!("{} fps, {:.1} Mbit/s, quality {}, loss {:.0}%, round trip {:.0} ms, work {:.1} ms", stats.1 / 5, stats.2 as f32 * 8.0 / 5e6, rate.quality, stats.3 * 100.0, rate.rtt, t.elapsed().as_secs_f32() * 1e3);
            stats = (Instant::now(), 0, 0, stats.3);
        }
    }
}

/// Only answer devices on the same private network.
fn local(a: &SocketAddr) -> bool { matches!(a, SocketAddr::V4(v) if v.ip().is_private() || v.ip().is_loopback() || v.ip().is_link_local()) }

/// Sound: 5 ms packets, each sent twice (one packet apart) so a single loss is not heard.
fn sound(sock: UdpSocket, target: Arc<Mutex<Option<SocketAddr>>>, _quit: Arc<AtomicBool>, test: bool) {
    let mut seq = 0u32;
    loop {
        if target.lock().unwrap().is_none() { thread::sleep(Duration::from_millis(50)); continue }
        let mut rec = if test { None } else {
            match Command::new("parec").args(["-d", "@DEFAULT_MONITOR@", "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=10"]).env("XDG_RUNTIME_DIR", "/var/run").stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                Ok(c) => Some(c), Err(_) => { thread::sleep(Duration::from_secs(2)); continue }
            }
        };
        let (mut prev, mut b, mut due) = (vec![], [0u8; 960], Instant::now());
        loop {
            let Some(to) = *target.lock().unwrap() else { break };
            match &mut rec {
                Some(c) => if c.stdout.as_mut().unwrap().read_exact(&mut b).is_err() { break },
                None => { due += Duration::from_millis(5); thread::sleep(due.saturating_duration_since(Instant::now()));
                    for i in 0..240 { let s = (((seq as u64 * 240 + i as u64) as f64 * 440.0 / 48000.0 * std::f64::consts::TAU).sin() * 1500.0) as i16; b[i * 4..i * 4 + 2].copy_from_slice(&s.to_le_bytes()); b[i * 4 + 2..i * 4 + 4].copy_from_slice(&s.to_le_bytes()) } }
            }
            seq = seq.wrapping_add(1);
            let mut p = vec![AUDIO]; p.extend(seq.to_le_bytes()); p.extend(b);
            sock.send_to(&p, to).ok();
            if !prev.is_empty() { sock.send_to(&prev, to).ok(); }
            prev = p;
        }
        if let Some(mut c) = rec { c.kill().ok(); c.wait().ok(); }
        if _quit.load(Relaxed) { return }
    }
}
