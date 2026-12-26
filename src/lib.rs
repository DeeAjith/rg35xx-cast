//! rgcast wire format (little endian), shared by the console sender and the viewer.
//!
//! The screen is cut into 32-pixel-high bands. Each band has a version that grows when its pixels change, and the
//! viewer reports the versions it holds every 10 ms. A band lost on the way is simply sent again with its *newest*
//! pixels, so one lost packet never delays the rest of the picture.
pub mod pixels;
pub mod settings;
pub const PORT: u16 = 8090;
pub const BAND: usize = 32;
pub const MAX_BANDS: usize = 64;
pub const CHUNK: usize = 1200; // payload per datagram: stays under the Wi-Fi MTU
pub const MAGIC: &[u8; 4] = b"RGC1";
pub const VIDEO: u8 = 1;
pub const AUDIO: u8 = 2;
pub const INFO: u8 = 3;
pub const LZ4: u8 = 0;
pub const JPEG: u8 = 1;
pub const VHEAD: usize = 20;

pub fn u32_at(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) }
pub fn u16_at(b: &[u8], i: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?)) }

/// How the viewer wants its picture. Quality: 0 automatic, 1 best, 2 good, 3 low data.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Opts { pub quality: u8, pub half: bool, pub slow: bool }
/// Viewer -> sender: "I am here, and this is what I have".
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status { pub session: u32, pub received: u32, pub echo: u32, pub audio: bool, pub opts: Opts, pub have: Vec<u32> }
impl Status {
    pub fn encode(&self) -> Vec<u8> {
        let mut o = MAGIC.to_vec();
        for v in [self.session, self.received, self.echo] { o.extend(v.to_le_bytes()) }
        o.push(self.audio as u8 | (self.opts.quality & 3) << 1 | (self.opts.half as u8) << 3 | (self.opts.slow as u8) << 4); // senders before 1.3 only look for "not 0"
         o.push(self.have.len() as u8);
        for v in &self.have { o.extend(v.to_le_bytes()) }
        o
    }
    pub fn decode(b: &[u8]) -> Option<Status> {
        if b.get(..4)? != MAGIC { return None }
        let n = *b.get(17)? as usize;
        if n > MAX_BANDS || b.len() != 18 + n * 4 { return None }
        Some(Status { session: u32_at(b, 4)?, received: u32_at(b, 8)?, echo: u32_at(b, 12)?, audio: b[16] & 1 != 0, opts: Opts { quality: b[16] >> 1 & 3, half: b[16] & 8 != 0, slow: b[16] & 16 != 0 }, have: (0..n).filter_map(|i| u32_at(b, 18 + i * 4)).collect() })
    }
}

/// Header of one piece of one band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece { pub codec: u8, pub band: u8, pub frag: u8, pub frags: u8, pub last: bool, pub session: u16, pub version: u32, pub stamp: u32, pub sent: u32 }
impl Piece {
    pub fn encode(&self, o: &mut Vec<u8>) {
        o.clear();
        o.extend([VIDEO, self.codec, self.band, self.frag, self.frags, self.last as u8]); o.extend(self.session.to_le_bytes());
        for v in [self.version, self.stamp, self.sent] { o.extend(v.to_le_bytes()) }
    }
    pub fn decode(b: &[u8]) -> Option<(Piece, &[u8])> {
        if *b.first()? != VIDEO || b.len() <= VHEAD { return None }
        let p = Piece { codec: b[1], band: b[2], frag: b[3], frags: b[4], last: b[5] != 0, session: u16_at(b, 6)?, version: u32_at(b, 8)?, stamp: u32_at(b, 12)?, sent: u32_at(b, 16)? };
        (p.frag < p.frags && (p.band as usize) < MAX_BANDS).then_some((p, &b[VHEAD..]))
    }
}

/// Collects the pieces of each band; hands back the payload once a band is whole.
#[derive(Default)]
pub struct Joiner { slots: Vec<(u32, u8, usize, Vec<Option<Vec<u8>>>)> }
impl Joiner {
    pub fn push(&mut self, p: &Piece, data: &[u8]) -> Option<Vec<u8>> {
        let i = p.band as usize;
        if self.slots.len() <= i { self.slots.resize_with(i + 1, || (0, 0, 0, vec![])) }
        let s = &mut self.slots[i];
        if s.0 != p.version || s.1 != p.codec || s.3.len() != p.frags as usize {
            if p.version < s.0 { return None } // late piece of an older picture
            *s = (p.version, p.codec, 0, vec![None; p.frags as usize]);
        }
        let f = &mut s.3[p.frag as usize];
        if f.is_none() { *f = Some(data.to_vec()); s.2 += 1 }
        if s.2 < s.3.len() { return None }
        let whole = s.3.iter().flatten().flatten().copied().collect();
        *s = (p.version, p.codec, 0, vec![None; p.frags as usize]);
        Some(whole)
    }
    pub fn clear(&mut self) { self.slots.clear() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_roundtrip_and_rejects_junk() {
        let s = Status { session: 7, received: 9, echo: 3, audio: true, opts: Opts { quality: 2, half: true, slow: true }, have: vec![1, 2, 3] };
        let e = s.encode();
        assert_eq!(Status::decode(&e), Some(s));
        for n in 0..e.len() { assert_eq!(Status::decode(&e[..n]), None) }
        assert_eq!(Status::decode(b"GET / HTTP/1.1\r\n\r\n........"), None);
    }
    #[test]
    fn pieces_join_in_any_order_and_old_ones_are_ignored() {
        let mut j = Joiner::default(); let mut b = vec![];
        let p = |frag, version| Piece { codec: LZ4, band: 2, frag, frags: 3, last: false, session: 1, version, stamp: 0, sent: 0 };
        p(1, 5).encode(&mut b); b.push(42);
        assert_eq!(Piece::decode(&b), Some((p(1, 5), &[42u8][..])));
        for n in 0..=VHEAD { assert!(Piece::decode(&b[..n]).is_none()) }
        assert!(j.push(&p(2, 5), b"c").is_none()); assert!(j.push(&p(0, 5), b"a").is_none());
        assert!(j.push(&p(0, 5), b"a").is_none(), "duplicates must not complete a band");
        assert!(j.push(&p(1, 4), b"x").is_none());
        assert_eq!(j.push(&p(1, 5), b"b").unwrap(), b"abc");
    }
}
