//! Stand-in for a console: a moving picture and a 440 Hz tone, for trying the viewer without one.
//! cargo run --release --no-default-features --example fake [--drop PERCENT]
use rgcast::*;
use std::{net::UdpSocket, thread, time::{Duration, Instant}};
fn main() {
    const W: usize = 640; const H: usize = 480; const BANDS: usize = H / BAND;
    let drop = std::env::args().skip_while(|a| a != "--drop").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0u32);
    let sock = UdpSocket::bind(("0.0.0.0", PORT)).expect("port in use"); sock.set_nonblocking(true).unwrap();
    let (start, session) = (Instant::now(), std::process::id() | 1); let ms = || start.elapsed().as_millis() as u32;
    let mut viewer: Option<(std::net::SocketAddr, Instant, Status)> = None;
    let (mut ver, mut at, mut old) = ([0u32; BANDS], [0u32; BANDS], vec![0u8; W * H * 4]);
    let (mut sent, mut seed, mut frame, mut seq, mut buf, mut pkt) = (0u32, 1u32, 0u32, 0u32, [0u8; 1500], vec![]);
    loop {
        thread::sleep(Duration::from_millis(1));
        while let Ok((n, from)) = sock.recv_from(&mut buf) {
            let Some(s) = Status::decode(&buf[..n]) else { continue };
            if viewer.as_ref().is_none_or(|v| v.0 != from) { if viewer.as_ref().is_some_and(|v| v.1.elapsed().as_secs() < 2) { continue } println!("viewer {from}"); seq = ms() / 5 }
            viewer = Some((from, Instant::now(), s));
        }
        if viewer.as_ref().is_some_and(|v| v.1.elapsed().as_secs() >= 2) { println!("viewer left"); viewer = None }
        let Some((to, _, st)) = &viewer else { continue };
        while st.audio && seq < ms() / 5 {
            seq += 1; let mut p = vec![AUDIO]; p.extend(seq.to_le_bytes());
            for i in 0..240 { let s = (((seq * 240 + i) as f64 * 440.0 / 48000.0 * std::f64::consts::TAU).sin() * 1500.0) as i16; for _ in 0..2 { p.extend(s.to_le_bytes()) } }
            sock.send_to(&p, to).ok();
        }
        if ms() * 60 / 1000 <= frame { continue }
        frame = ms() * 60 / 1000; let mine = st.session == session;
        if frame % 30 == 0 || !mine { let mut p = vec![INFO]; for x in [session, W as u32, H as u32] { p.extend(x.to_le_bytes()) } sock.send_to(&p, to).ok(); }
        let (cx, cy) = (320.0 + 200.0 * (ms() as f32 / 700.0).sin(), 240.0 + 150.0 * (ms() as f32 / 450.0).cos());
        let now: Vec<u8> = (0..W * H).flat_map(|i| { let (x, y) = (i % W, i / W); if (x as f32 - cx).hypot(y as f32 - cy) < 40.0 { [60, 200, 255, 0] } else { [(y / 4) as u8 + 20, (x / 80 * 20) as u8, 60, 0] } }).collect();
        let todo: Vec<usize> = (0..BANDS).filter(|&b| { let r = b * BAND * W * 4..(b + 1) * BAND * W * 4; let new = now[r.clone()] != old[r] || ver[b] == 0; if new { ver[b] = frame } new || (!mine || st.have.get(b) != Some(&ver[b])) && ms() - at[b] > 40 }).collect();
        for &b in &todo {
            at[b] = ms(); let z = lz4_flex::block::compress(&now[b * BAND * W * 4..(b + 1) * BAND * W * 4]); let n = z.len().div_ceil(CHUNK);
            for (f, c) in z.chunks(CHUNK).enumerate() {
                sent += 1; Piece { codec: LZ4, band: b as u8, frag: f as u8, frags: n as u8, last: Some(&b) == todo.last() && f == n - 1, session: session as u16, version: ver[b], stamp: ms(), sent }.encode(&mut pkt);
                pkt.extend(c); seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if (seed >> 16) % 100 >= drop { sock.send_to(&pkt, to).ok(); }
            }
        }
        old = now;
    }
}
