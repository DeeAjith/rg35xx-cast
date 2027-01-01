//! Viewer for Mac, Windows and Linux. Finds the console by itself, shows its screen, plays its sound.
//! Usage: rgcast-view [IP[:PORT]] [--test] (--test prints numbers once a second)   Keys: S settings, F full screen, M sound, Esc/Q quit
#![cfg_attr(windows, windows_subsystem = "windows")]
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rgcast::{settings::{self, Settings}, *};
use std::{collections::VecDeque, net::{SocketAddr, UdpSocket}, num::NonZeroU32, path::PathBuf, sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc, Mutex}, thread, time::{Duration, Instant}};
use winit::{application::ApplicationHandler, dpi::LogicalSize, event::{ElementState, MouseButton, WindowEvent}, event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy}, keyboard::{Key, NamedKey}, window::{Fullscreen, Window, WindowId}};

#[derive(Default)]
struct Picture { w: usize, h: usize, px: Vec<u32> }
enum Msg { Draw, Title(String), Numbers(f32, f32, u32, bool) } // frames and Mbit a second, packets lost, over USB
struct Sound { q: VecDeque<f32>, playing: bool, gaps: u32, hold: usize, gain: f32 } // hold: samples in hand before playing
const SLACK: usize = 48 * 2 * 75; // this much further behind than `hold`: skip ahead
impl Sound {
    fn set(&mut self, s: &Settings) { self.hold = 96 * s.delay_ms(); self.gain = s.volume(); let n = self.q.len().saturating_sub(self.hold) & !1; self.q.drain(..n); }
    fn next(&mut self) -> [f32; 2] {
        if !self.playing && self.q.len() >= self.hold { self.playing = true }
        if self.playing { if let (Some(l), Some(r)) = (self.q.pop_front(), self.q.pop_front()) { return [l * self.gain, r * self.gain] } self.playing = false; self.gaps += 1 }
        [0.0; 2]
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let host = a.iter().find(|x| !x.starts_with('-')).and_then(|x| x.parse::<SocketAddr>().ok().or_else(|| Some(SocketAddr::new(x.parse().ok()?, PORT))));
    let el = EventLoop::<Msg>::with_user_event().build().expect("event loop");
    el.set_control_flow(ControlFlow::Wait);
    let set = file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(Settings::default, |t| Settings::load(&t));
    let (pic, sound, share) = (Arc::new(Mutex::new(Picture::default())), Arc::new(Mutex::new(Sound { q: VecDeque::new(), playing: false, gaps: 0, hold: 0, gain: 1.0 })), Arc::new(Mutex::new(set)));
    sound.lock().unwrap().set(&set);
    { let (p, s, on, out, test) = (pic.clone(), sound.clone(), share.clone(), el.create_proxy(), a.iter().any(|x| x == "--test")); thread::spawn(move || net(host, p, s, on, out, test)); }
    if host.is_none() { thread::spawn(cable); }
    let _stream = speaker(sound.clone());
    el.run_app(&mut App { pic, sound, share, set, menu: None, numbers: String::new(), at: (0.0, 0.0), area: (0, 0, 1, 1), win: None, surf: None }).expect("window");
}

/// Where the settings are kept.
fn file() -> Option<PathBuf> {
    let v = |n| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let d = if cfg!(windows) { v("APPDATA")? } else if cfg!(target_os = "macos") { v("HOME")?.join("Library/Application Support") } else { v("XDG_CONFIG_HOME").or_else(|| Some(v("HOME")?.join(".config")))? };
    Some(d.join("rg35xx-cast.txt"))
}

fn speaker(s: Arc<Mutex<Sound>>) -> Option<cpal::Stream> {
    let d = cpal::default_host().default_output_device()?;
    let own = d.default_output_config().ok().map(|c| (c.channels(), c.sample_rate().0)); // Windows only takes the format the device is set to
    let st = [Some((2, 48000, cpal::BufferSize::Fixed(256))), Some((2, 48000, cpal::BufferSize::Default)), own.map(|(c, r)| (c, r, cpal::BufferSize::Default))].into_iter().flatten().find_map(|(ch, rate, size)| {
        let (s, c, mut at, mut now) = (s.clone(), cpal::StreamConfig { channels: ch, sample_rate: cpal::SampleRate(rate), buffer_size: size }, 0u32, [0f32; 2]);
        d.build_output_stream(&c, move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let mut s = s.lock().unwrap();
            for o in out.chunks_mut(ch as usize) {
                at += 48000;
                while at >= rate { at -= rate; now = s.next() } // ponytail: nearest sample, interpolate if 44.1 kHz devices sound rough
                if let [l, r, rest @ ..] = o { *l = now[0]; *r = now[1]; rest.fill(0.0) } else { o.fill((now[0] + now[1]) / 2.0) }
            }
        }, |e| eprintln!("sound: {e}"), None).map_err(|e| eprintln!("no sound at {rate} Hz, {ch} channels: {e}")).ok()
    })?;
    st.play().ok()?; Some(st)
}

/// Keeps the screen on for as long as it exists.
#[cfg(windows)]
struct Awake;
#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" { fn SetThreadExecutionState(flags: u32) -> u32; }
#[cfg(windows)]
impl Awake { fn new() -> Self { unsafe { SetThreadExecutionState(0x8000_0003); } Awake } } // continuous, system and display
#[cfg(windows)]
impl Drop for Awake { fn drop(&mut self) { unsafe { SetThreadExecutionState(0x8000_0000); } } }

#[cfg(not(windows))]
struct Awake(Option<std::process::Child>);
#[cfg(not(windows))]
impl Awake {
    fn new() -> Self {
        use std::process::{Command, Stdio};
        // both helpers end when this app does: caffeinate watches its pid, cat sees its input close
        let mut c = if cfg!(target_os = "macos") { let mut c = Command::new("/usr/bin/caffeinate"); c.args(["-d", "-w", &std::process::id().to_string()]); c }
            else { let mut c = Command::new("systemd-inhibit"); c.args(["--what=idle", "--who=RG35XX Cast", "--why=Showing the console", "cat"]); c };
        Awake(c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok())
    }
}
#[cfg(not(windows))]
impl Drop for Awake { fn drop(&mut self) { if let Some(mut c) = self.0.take() { drop(c.stdin.take()); if cfg!(target_os = "macos") { c.kill().ok(); } c.wait().ok(); } } }

/// The console is on a USB cable. It is then used instead of Wi-Fi, unless the settings say otherwise.
static WIRED: AtomicBool = AtomicBool::new(false);

/// Carries the console's packets between the USB cable and a local UDP port, so `net` works the same as over Wi-Fi (other end: console/usbshare.py).
fn cable() {
    use nusb::{transfer::{Buffer, Bulk, In, Out, TransferError}, MaybeFuture};
    let link = || -> Option<()> {
        let d = nusb::list_devices().wait().ok()?.find(|d| (d.vendor_id(), d.product_id()) == (0x1d6b, 0x0105) && d.interfaces().any(|i| (i.class(), i.subclass(), i.protocol()) == (0xff, 0x52, 0x47)))?;
        let face = d.open().wait().ok()?.claim_interface(0).wait().map_err(|e| eprintln!("usb: {e}")).ok()?;
        let all: Vec<u8> = face.descriptor()?.endpoints().map(|e| e.address()).collect(); let at = |i: bool| all.iter().copied().find(|a| (a & 0x80 != 0) == i); // the console's kernel numbers them as it likes
        let (mut down, mut up) = (face.endpoint::<Bulk, In>(at(true)?).ok()?, face.endpoint::<Bulk, Out>(at(false)?).ok()?);
        let sock = UdpSocket::bind(("127.0.0.1", PORT)).map_err(|e| eprintln!("usb: {e}")).ok()?; sock.set_read_timeout(Some(Duration::from_millis(200))).ok()?;
        let viewer = Mutex::new(None); WIRED.store(true, Relaxed);
        thread::scope(|s| {
            s.spawn(|| { let mut b = [0u8; 512]; while WIRED.load(Relaxed) { if let Ok((n, from)) = sock.recv_from(&mut b) {
                *viewer.lock().unwrap() = Some(from); up.transfer_blocking(b[..n].to_vec().into(), Duration::from_millis(200));
            } } });
            for _ in 0..8 { down.submit(Buffer::new(16384)) }
            loop {
                let Some(c) = down.wait_next_complete(Duration::from_secs(1)) else { continue };
                match c.status { Ok(()) => {} Err(TransferError::Stall) => { down.cancel_all(); break } Err(_) => break }
                if let Some(to) = *viewer.lock().unwrap() { for p in batched(&c.buffer) { sock.send_to(p, to).ok(); } }
                let mut b = c.buffer; b.clear(); down.submit(b);
            }
            WIRED.store(false, Relaxed);
        });
        Some(())
    };
    loop { link(); thread::sleep(Duration::from_secs(1)) }
}
/// The packets in one USB transfer: [u16 length][packet]..., where a zero length is padding.
fn batched(mut b: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || loop { let n = u16_at(b, 0)? as usize; let p = b.get(2..2 + n)?; b = &b[2 + n..]; if n > 0 { return Some(p) } })
}
#[cfg(test)]
#[test]
fn usb_batches() {
    let all = |b: &[u8]| batched(b).map(<[u8]>::to_vec).collect::<Vec<_>>();
    assert_eq!(all(b"\x02\0ab\x01\0c\0\0"), [b"ab".to_vec(), b"c".to_vec()]);
    assert_eq!(all(b"\x01\0a\x09\0cut"), [b"a".to_vec()]); assert!(all(b"").is_empty() && all(b"\x01").is_empty());
}

fn net(fixed: Option<SocketAddr>, pic: Arc<Mutex<Picture>>, sound: Arc<Mutex<Sound>>, share: Arc<Mutex<Settings>>, out: EventLoopProxy<Msg>, test: bool) {
    let sock = UdpSocket::bind("0.0.0.0:0").expect("udp socket"); sock.set_broadcast(true).ok(); sock.set_read_timeout(Some(Duration::from_millis(4))).ok();
    socket2::SockRef::from(&sock).set_recv_buffer_size(4 << 20).ok();
    let (mut peer, mut st, mut join): (Option<SocketAddr>, Status, Joiner) = Default::default();
    let (mut told, mut heard, mut hello, mut aseq, mut dirty) = (Instant::now(), Instant::now(), Instant::now() - Duration::from_secs(9), 0u32, false);
    let (mut buf, mut sec, mut frames, mut bytes, mut since) = ([0u8; 2048], Instant::now(), 0u32, 0usize, Instant::now());
    let mut kinds = [0u32; 2]; let (mut top, mut gone) = (0u32, 0u32); let mut searching = true;
    let wait = |lost: bool| { *pic.lock().unwrap() = Picture { w: pixels::W, h: pixels::H, px: pixels::waiting(lost) }; out.send_event(Msg::Title(if lost { "connection lost, searching..." } else { "searching for the console..." }.into())).ok(); out.send_event(Msg::Draw).ok(); };
    wait(false); let mut awake = None; // a computer nobody touches would switch its screen off mid-game
    loop {
        let got = sock.recv_from(&mut buf).ok();
        let now = Instant::now(); let plugged = WIRED.load(Relaxed); let wired = plugged && !share.lock().unwrap().wifi(); let ok = |a: &SocketAddr| !plugged || a.ip().is_loopback() == wired;
        if peer.is_some_and(|p| !ok(&p)) { peer = None; searching = true; dirty = false; hello = now - Duration::from_secs(9) } // the cable was plugged in, or the setting changed
        if let Some((n, from)) = got {
            if !ok(&from) { continue }
            let b = &buf[..n];
            if b.first() == Some(&INFO) && n == 13 && peer.is_none_or(|p| p == from) {
                let (s, w, h) = (u32_at(b, 1).unwrap(), u32_at(b, 5).unwrap() as usize, u32_at(b, 9).unwrap() as usize);
                if w == 0 || h == 0 || w > 4096 || h > BAND * MAX_BANDS { continue }
                heard = now; peer = Some(from);
                if s != st.session || searching {
                    st = Status { session: s, have: vec![0; h.div_ceil(BAND)], ..Default::default() }; join.clear(); aseq = 0; top = 0; searching = false;
                    *pic.lock().unwrap() = Picture { w, h, px: vec![0; w * h] }; told = now - Duration::from_secs(1);
                    if awake.is_none() { awake = Some(Awake::new()) }
                }
            } else if Some(from) == peer {
                heard = now;
                if let Some((p, data)) = Piece::decode(b) {
                    if p.session != st.session as u16 || p.band as usize >= st.have.len() { continue }
                    st.received = st.received.wrapping_add(1); st.echo = p.stamp; bytes += n;
                    if p.sent > top { gone += p.sent - top - 1; top = p.sent } else { gone = gone.saturating_sub(1) }
                    if p.version >= st.have[p.band as usize] {
                        if let Some(whole) = join.push(&p, data) {
                            if paint(&pic, &p, &whole) { st.have[p.band as usize] = p.version; if !dirty { dirty = true; since = now } kinds[(p.codec & 1) as usize] += 1 }
                        }
                    }
                    if p.last && dirty { frames += 1; dirty = false; out.send_event(Msg::Draw).ok(); }
                } else if b[0] == AUDIO && n == 965 {
                    let q = u32_at(b, 1).unwrap();
                    if q > aseq || aseq.wrapping_sub(q) > 400 {
                        aseq = q; let mut s = sound.lock().unwrap();
                        s.q.extend(b[5..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0));
                        if s.q.len() > s.hold + SLACK { let n = (s.q.len() - s.hold) & !1; s.q.drain(..n); }
                    }
                }
            }
        }
        if dirty && now - since > Duration::from_millis(20) { dirty = false; frames += 1; out.send_event(Msg::Draw).ok(); } // the frame's last piece got lost
        if let Some(p) = peer {
            if now - told >= Duration::from_millis(10) { told = now; { let s = share.lock().unwrap(); (st.audio, st.opts) = (s.volume() > 0.0, s.opts()); } sock.send_to(&st.encode(), p).ok(); }
            if now - heard > Duration::from_secs(2) { peer = None; searching = true; dirty = false; wait(true); awake = None; }
        } else if now - hello > Duration::from_millis(500) {
            hello = now; let m = { let s = share.lock().unwrap(); Status { audio: s.volume() > 0.0, opts: s.opts(), ..Default::default() } }.encode();
            match fixed { Some(f) => { sock.send_to(&m, f).ok(); } None => { if !wired { sock.send_to(&m, ("255.255.255.255", PORT)).ok(); } if wired || !plugged { sock.send_to(&m, ("127.0.0.1", PORT)).ok(); } } }
        }
        if sec.elapsed() >= Duration::from_secs(1) {
            let e = sec.elapsed().as_secs_f32();
            if peer.is_some() { out.send_event(Msg::Numbers(frames as f32 / e, bytes as f32 * 8.0 / e / 1e6, gone, wired)).ok(); }
            if test { let mut s = sound.lock().unwrap(); println!("{} {:.0} fps, {:.1} Mbit/s, bands exact/jpeg {}/{}, packets lost {}, sound {} ms gaps {}", if wired { "usb" } else { "wifi" }, frames as f32 / e, bytes as f32 * 8.0 / e / 1e6, kinds[0], kinds[1], gone, s.q.len() / 96, s.gaps); s.gaps = 0; }
            (sec, frames, bytes, kinds, gone) = (Instant::now(), 0, 0, [0; 2], 0);
        }
    }
}

fn paint(pic: &Mutex<Picture>, p: &Piece, data: &[u8]) -> bool {
    let (w, h) = { let g = pic.lock().unwrap(); (g.w, g.h) };
    let y = p.band as usize * BAND;
    if y >= h { return false }
    let bh = BAND.min(h - y);
    let px: Vec<u32> = if p.codec == LZ4 {
        // the band may carry padding at the end of each row, so its exact size is only bounded here
        let Ok(d) = lz4_flex::block::decompress(data, (w * 4 + 4096) * bh) else { return false };
        let pitch = d.len() / bh; if pitch < w * 4 { return false }
        d.chunks_exact(pitch).take(bh).flat_map(|r| r[..w * 4].chunks_exact(4)).map(|c| u32::from_le_bytes([c[0], c[1], c[2], 0])).collect()
    } else {
        let mut j = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(data));
        let Ok(d) = j.decode() else { return false };
        if j.dimensions() != Some((w, bh)) || d.len() != w * bh * 3 { return false }
        d.chunks_exact(3).map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect()
    };
    let mut g = pic.lock().unwrap();
    if px.len() != w * bh || g.px.len() != w * h { return false }
    g.px[y * w..(y + bh) * w].copy_from_slice(&px); true
}

type Surf = softbuffer::Surface<Arc<Window>, Arc<Window>>;
struct App { pic: Arc<Mutex<Picture>>, sound: Arc<Mutex<Sound>>, share: Arc<Mutex<Settings>>, set: Settings, menu: Option<usize>, numbers: String, at: (f64, f64), area: (usize, usize, usize, usize), win: Option<Arc<Window>>, surf: Option<Surf> }
impl App {
    fn draw(&mut self) {
        let (Some(win), Some(surf)) = (&self.win, &mut self.surf) else { return };
        let s = win.inner_size();
        let (Some(sw), Some(sh)) = (NonZeroU32::new(s.width), NonZeroU32::new(s.height)) else { return };
        if surf.resize(sw, sh).is_err() { return }
        let Ok(mut out) = surf.buffer_mut() else { return };
        let g = self.pic.lock().unwrap(); let (sw, sh) = (s.width as usize, s.height as usize);
        out.fill(0);
        if g.w > 0 {
            let menu = self.menu.map(|sel| {
                let mut px: Vec<u32> = (0..pixels::W * pixels::H).map(|i| g.px[i / pixels::W * g.h / pixels::H * g.w + i % pixels::W * g.w / pixels::W]).collect();
                settings::draw(&mut px, &self.set, sel, &self.numbers); px
            });
            let (gw, gh, src, size) = match &menu { Some(m) => (pixels::W, pixels::H, m, 0), None => (g.w, g.h, &g.px, self.set.size()) };
            let k = (sw as f32 / gw as f32).min(sh as f32 / gh as f32); let k = if size == 1 && k >= 1.0 { k.floor() } else { k };
            let (dw, dh) = if size == 2 { (sw, sh) } else { (((gw as f32 * k) as usize).clamp(1, sw), ((gh as f32 * k) as usize).clamp(1, sh)) }; let (ox, oy) = ((sw - dw) / 2, (sh - dh) / 2);
            self.area = (ox, oy, dw, dh);
            let xs: Vec<usize> = (0..dw).map(|x| x * gw / dw).collect(); let mut prev = usize::MAX;
            for y in 0..dh {
                let sy = y * gh / dh; let o = (oy + y) * sw + ox;
                if sy == prev { out.copy_within(o - sw..o - sw + dw, o) } else { let r = &src[sy * gw..(sy + 1) * gw]; for (d, &x) in out[o..o + dw].iter_mut().zip(&xs) { *d = r[x] } prev = sy }
            }
        }
        drop(g); out.present().ok();
    }
    fn redraw(&self) { if let Some(w) = &self.win { w.request_redraw() } }
    fn full_screen(&self) { if let Some(w) = &self.win { w.set_fullscreen(if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) }) } }
    fn apply(&mut self) {
        *self.share.lock().unwrap() = self.set; self.sound.lock().unwrap().set(&self.set);
        if let Some(f) = file() { if let Some(d) = f.parent() { std::fs::create_dir_all(d).ok(); } std::fs::write(f, self.set.save()).ok(); }
    }
    /// Enter or a click (`None`), or an arrow, on a row of the menu.
    fn choose(&mut self, row: usize, right: Option<bool>) {
        if row < settings::ROWS.len() { self.set.change(row, right); self.apply() }
        else if right.is_none() { if row == settings::ROWS.len() { self.full_screen() } else { self.menu = None } }
    }
    fn key(&mut self, k: Key<&str>) -> bool {
        let last = settings::ROWS.len() + settings::EXTRA.len() - 1;
        match (k, self.menu) {
            (Key::Named(NamedKey::Escape), None) => return false,
            (Key::Character(c), _) if c.eq_ignore_ascii_case("q") => return false,
            (Key::Character(c), _) if c.eq_ignore_ascii_case("f") => self.full_screen(),
            (Key::Character(c), _) if c.eq_ignore_ascii_case("m") => { self.set.mute(); self.apply() }
            (Key::Character(c), m) if c.eq_ignore_ascii_case("s") => self.menu = if m.is_some() { None } else { Some(0) },
            (Key::Named(NamedKey::Escape), _) => self.menu = None,
            (Key::Named(NamedKey::ArrowUp), Some(r)) => self.menu = Some(r.checked_sub(1).unwrap_or(last)),
            (Key::Named(NamedKey::ArrowDown), Some(r)) => self.menu = Some(if r == last { 0 } else { r + 1 }),
            (Key::Named(NamedKey::ArrowLeft), Some(r)) => self.choose(r, Some(false)),
            (Key::Named(NamedKey::ArrowRight), Some(r)) => self.choose(r, Some(true)),
            (Key::Named(NamedKey::Enter | NamedKey::Space), Some(r)) => self.choose(r, None),
            _ => return true,
        }
        self.redraw(); true
    }
    /// The menu row under the mouse.
    fn pointed(&self) -> Option<usize> {
        let (ox, oy, dw, dh) = self.area; let (x, y) = (self.at.0 as usize, self.at.1 as usize);
        settings::row_at(x.checked_sub(ox)? * pixels::W / dw, y.checked_sub(oy)? * pixels::H / dh)
    }
}
impl ApplicationHandler<Msg> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() { return }
        let a = Window::default_attributes().with_title("RG35XX Cast").with_inner_size(LogicalSize::new(960, 720));
        #[cfg(windows)]
        let a = a.with_window_icon(<winit::window::Icon as winit::platform::windows::IconExtWindows>::from_resource(1, None).ok());
        let w = Arc::new(el.create_window(a).expect("window"));
        let c = softbuffer::Context::new(w.clone()).expect("display"); self.surf = Some(softbuffer::Surface::new(&c, w.clone()).expect("surface")); self.win = Some(w);
    }
    fn user_event(&mut self, _: &ActiveEventLoop, m: Msg) {
        let Some(w) = &self.win else { return };
        match m {
            Msg::Draw => w.request_redraw(),
            Msg::Title(t) => { w.set_title(&format!("RG35XX Cast  ·  {t}")); self.numbers.clear() }
            Msg::Numbers(fps, mbit, lost, usb) => { w.set_title(&format!("RG35XX Cast  ·  {fps:.0} fps{}  ·  S: settings", if usb { "  ·  USB" } else { "" })); self.numbers = format!("{fps:.0} fps   {mbit:.1} Mbit/s   {lost} lost"); if self.menu.is_some() { w.request_redraw() } }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::CursorMoved { position: p, .. } => { self.at = (p.x, p.y); if self.menu.is_some() { if let Some(r) = self.pointed() { if self.menu != Some(r) { self.menu = Some(r); self.redraw() } } } }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
                match (button, self.menu, self.pointed()) { (MouseButton::Right, None, _) => self.menu = Some(0), (MouseButton::Left, Some(_), Some(r)) => self.choose(r, None), (_, Some(_), _) => self.menu = None, _ => {} }
                self.redraw()
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => if !self.key(event.logical_key.as_ref()) { el.exit() },
            _ => {}
        }
    }
}
