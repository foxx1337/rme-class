//! SysEx framing, 7-bit packing, and register parity.

use crate::error::{Error, Result};

/// Maximum SysEx frame size, matching oscmix `midiread`.
pub const SYSEX_MAX: usize = 8192;

pub const MFR_ID: u32 = 0x200d;
pub const DEV_ID: u8 = 0x10;
pub const HEADER: [u8; 5] = [0xf0, 0x00, 0x20, 0x0d, 0x10];

/// Pack a 32-bit word into five MIDI data bytes (`putle32_7bit`).
pub fn pack_7bit(v: u32) -> [u8; 5] {
    [
        (v & 0x7f) as u8,
        ((v >> 7) & 0x7f) as u8,
        ((v >> 14) & 0x7f) as u8,
        ((v >> 21) & 0x7f) as u8,
        ((v >> 28) & 0x0f) as u8,
    ]
}

/// Unpack five MIDI data bytes into a 32-bit word (`getle32_7bit`).
pub fn unpack_7bit(b: &[u8]) -> Result<u32> {
    if b.len() < 5 {
        return Err(Error::BadSysex);
    }
    if b[4] & 0xf0 != 0 {
        return Err(Error::BadSysex);
    }
    let mut v = (b[0] & 0x7f) as u32;
    v |= ((b[1] & 0x7f) as u32) << 7;
    v |= ((b[2] & 0x7f) as u32) << 14;
    v |= ((b[3] & 0x7f) as u32) << 21;
    v |= ((b[4] & 0x0f) as u32) << 28;
    Ok(v)
}

/// Encode a register write word with inverted even parity in bit 31.
pub fn encode_register_word(reg: u16, val: u16) -> u32 {
    let reg = (reg & 0x7fff) as u32;
    let val = (val & 0xffff) as u32;
    let mut regval = (reg << 16) | val;
    let mut par = (regval >> 16) ^ regval;
    par ^= par >> 8;
    par ^= par >> 4;
    par ^= par >> 2;
    par ^= par >> 1;
    regval |= ((!par) & 1) << 31;
    regval
}

/// Decode a register word. Checks parity. Value is sign-extended from 16 bits.
pub fn decode_register_word(word: u32) -> Result<(u16, i16)> {
    if !parity_ok(word) {
        return Err(Error::BadParity { word });
    }
    let reg = ((word >> 16) & 0x7fff) as u16;
    let raw = (word & 0xffff) as u16;
    let val = raw as i16;
    Ok((reg, val))
}

/// True when bit 31 holds inverted even parity of the remaining bits.
pub fn parity_ok(word: u32) -> bool {
    let mut par = word ^ (word >> 16) ^ 1;
    par ^= par >> 8;
    par ^= par >> 4;
    par ^= par >> 2;
    par ^= par >> 1;
    par & 1 == 0
}

/// Build a complete register-write SysEx packet (sub-id 0).
pub fn encode_register_packet(reg: u16, val: u16) -> [u8; 12] {
    let word = encode_register_word(reg, val);
    let p = pack_7bit(word);
    [
        0xf0, 0x00, 0x20, 0x0d, 0x10, 0x00, p[0], p[1], p[2], p[3], p[4], 0xf7,
    ]
}

/// Encode a SysEx packet with manufacturer, device, and sub-id.
pub fn encode_packet(subid: u8, payload_7bit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(7 + payload_7bit.len());
    out.extend_from_slice(&HEADER);
    out.push(subid & 0x7f);
    out.extend_from_slice(payload_7bit);
    out.push(0xf7);
    out
}

/// Empty meter-request packet (sub-id 2).
pub fn encode_meter_request() -> Vec<u8> {
    encode_packet(2, &[])
}

/// Encode a 4-byte little-endian payload as a 5-byte SysEx group (loopback / EQD).
pub fn encode_u32_payload(subid: u8, value: u32) -> Vec<u8> {
    encode_packet(subid, &pack_7bit(value))
}

/// Decode an RME UCX II SysEx frame into sub-id and 32-bit words.
pub fn decode_rme_packet(frame: &[u8]) -> Result<(u8, Vec<u32>)> {
    if frame.len() < 7 || frame[0] != 0xf0 || frame[frame.len() - 1] != 0xf7 {
        return Err(Error::BadSysex);
    }
    if frame[1] != 0x00 || frame[2] != 0x20 || frame[3] != 0x0d || frame[4] != DEV_ID {
        return Err(Error::BadSysex);
    }
    let subid = frame[5];
    let data = &frame[6..frame.len() - 1];
    if data.len() % 5 != 0 {
        return Err(Error::BadSysex);
    }
    let mut words = Vec::with_capacity(data.len() / 5);
    for chunk in data.chunks_exact(5) {
        words.push(unpack_7bit(chunk)?);
    }
    Ok((subid, words))
}

/// Reassemble `F0` … `F7` frames from a MIDI byte stream.
///
/// Holds a partial frame across reads. Drops a frame larger than [`SYSEX_MAX`].
/// Skips non-SysEx bytes. Sequencer fragments that split a SysEx across events
/// are handled by feeding each fragment through [`Self::push`].
#[derive(Debug, Default)]
pub struct SysExAssembler {
    buf: Vec<u8>,
    in_sysex: bool,
}

impl SysExAssembler {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
            in_sysex: false,
        }
    }

    /// Push bytes and return every complete frame found.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        for &b in bytes {
            if !self.in_sysex {
                if b == 0xf0 {
                    self.in_sysex = true;
                    self.buf.clear();
                    self.buf.push(b);
                }
                continue;
            }
            if b == 0xf0 {
                // Restart on a new start byte, dropping the incomplete frame.
                self.buf.clear();
                self.buf.push(b);
                continue;
            }
            if self.buf.len() >= SYSEX_MAX {
                self.buf.clear();
                self.in_sysex = false;
                if b == 0xf0 {
                    self.in_sysex = true;
                    self.buf.push(b);
                }
                continue;
            }
            self.buf.push(b);
            if b == 0xf7 {
                frames.push(std::mem::take(&mut self.buf));
                self.in_sysex = false;
            }
        }
        frames
    }

    /// True when a partial frame is buffered.
    pub fn pending(&self) -> bool {
        self.in_sysex
    }
}

/// Standard MIDI base128 encode (oscmix `base128enc`). Used to confirm packing.
pub fn base128enc(src: &[u8]) -> Vec<u8> {
    let mut dst = Vec::new();
    let mut b: u32 = 0;
    let mut i = 0;
    for &byte in src {
        b = ((byte as u32) << i) | b;
        dst.push((b & 0x7f) as u8);
        b >>= 7;
        i += 1;
        if i == 7 {
            dst.push(b as u8);
            b = 0;
            i = 0;
        }
    }
    if i > 0 {
        dst.push(b as u8);
    }
    dst
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_register_packets() {
        assert_eq!(
            encode_register_packet(0x0000, 0x0001),
            [0xf0, 0x00, 0x20, 0x0d, 0x10, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0xf7]
        );
        assert_eq!(
            encode_register_packet(0x3e04, 0x67cd),
            [0xf0, 0x00, 0x20, 0x0d, 0x10, 0x00, 0x4d, 0x4f, 0x11, 0x70, 0x0b, 0xf7]
        );
        assert_eq!(
            encode_register_packet(0x3f00, 0x0000),
            [0xf0, 0x00, 0x20, 0x0d, 0x10, 0x00, 0x00, 0x00, 0x00, 0x78, 0x0b, 0xf7]
        );
        assert_eq!(
            encode_register_packet(0x0008, 0x0078),
            [0xf0, 0x00, 0x20, 0x0d, 0x10, 0x00, 0x78, 0x00, 0x20, 0x00, 0x00, 0xf7]
        );
    }

    #[test]
    fn pack_matches_base128enc() {
        for &(reg, val) in &[
            (0u16, 1u16),
            (0x3e04, 0x67cd),
            (0x3f00, 0),
            (0x2000, 0x8123),
        ] {
            let word = encode_register_word(reg, val);
            let le = word.to_le_bytes();
            let packed = pack_7bit(word);
            assert_eq!(&base128enc(&le), &packed);
            assert_eq!(unpack_7bit(&packed).unwrap(), word);
        }
    }

    #[test]
    fn parity_round_trip_and_reject() {
        let word = encode_register_word(0x1234, 0xabcd);
        let (reg, val) = decode_register_word(word).unwrap();
        assert_eq!(reg, 0x1234);
        assert_eq!(val, 0xabcd_u16 as i16);
        let bad = word ^ (1 << 31);
        assert!(matches!(
            decode_register_word(bad),
            Err(Error::BadParity { .. })
        ));
    }

    #[test]
    fn sign_extend_negative_value() {
        let word = encode_register_word(0x0500, (-60i16) as u16);
        let (_, val) = decode_register_word(word).unwrap();
        assert_eq!(val, -60);
    }

    #[test]
    fn assembler_split_junk_oversize_truncated() {
        let pkt = encode_register_packet(0x0000, 1);
        let mut a = SysExAssembler::new();
        assert!(a.push(&[0x90, 0x40, 0x7f]).is_empty());
        let frames = a.push(&pkt[..4]);
        assert!(frames.is_empty());
        assert!(a.pending());
        let frames = a.push(&pkt[4..]);
        assert_eq!(frames, vec![pkt.to_vec()]);

        let mut a = SysExAssembler::new();
        let mut junk = vec![0x00, 0xfe];
        junk.extend_from_slice(&pkt);
        junk.extend_from_slice(&pkt);
        let frames = a.push(&junk);
        assert_eq!(frames.len(), 2);

        let mut a = SysExAssembler::new();
        let mut huge = vec![0xf0];
        huge.extend(std::iter::repeat(0x01).take(SYSEX_MAX));
        huge.push(0xf7);
        let frames = a.push(&huge);
        assert!(frames.is_empty());

        let mut a = SysExAssembler::new();
        a.push(&pkt[..pkt.len() - 1]);
        assert!(a.pending());
        assert!(a.push(&[]).is_empty());
    }

    #[test]
    fn decode_rme_packet_words() {
        let pkt = encode_register_packet(0x3e04, 0x67cd);
        let (sub, words) = decode_rme_packet(&pkt).unwrap();
        assert_eq!(sub, 0);
        assert_eq!(words.len(), 1);
        let (reg, val) = decode_register_word(words[0]).unwrap();
        assert_eq!(reg, 0x3e04);
        assert_eq!(val, 0x67cd);
    }
}
