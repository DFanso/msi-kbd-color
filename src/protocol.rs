//! Packet layouts for the SteelSeries KLC controller.
//!
//! Sources: github.com/Askannz/msi-perkeyrgb (static colors, recorded SteelSeries Engine
//! presets) and TauAkiou's effect notes in the same repo. Everything is checked against
//! those recorded packets in the tests below.
//!
//! - 0x0e "key" report (524 bytes): `[0x0e, 0, region, 0]` + 42 x 12-byte key entries
//!   + 16-byte trailer. A key entry is
//!   `[base rgb][reactive rgb][reactive ms u16 LE][effect id][mode][0][keycode]`,
//!   mode 1 = static, 8 = reactive, 0 = run effect `effect id`.
//! - 0x0b "effect" report (524 bytes): up to 16 transitions of 8 bytes at offset 2,
//!   `[id or step#][0][dr][dg][db][0][ticks u16 LE]`, start color at 0x84 as three
//!   u16 LE values of `color * 16`, `ff 00`, wave block at 0x8c
//!   (`origin x, origin y, x on/off, y on/off, wavelength`, all u16 LE), step count at
//!   0x96, total ticks u16 LE at 0x98, inward flag at 0x9a.
//!   Each step adds its signed per-tick delta (in color*16 units) for `ticks` ticks.
//! - 0x09 "refresh" output report (64 bytes) applies everything.

pub const FEATURE_LEN: usize = 524;
pub const KEYS_PER_REGION: usize = 42;
pub const MAX_STEPS: usize = 16;

/// Region IDs. The firmware ignores key codes that don't exist in a region, so we send
/// every code 1..=255 to every region (the msi-perkeyrgb key lists miss keys on the GL65).
pub const REGIONS: [u8; 4] = [0x2a, 0x0b, 0x18, 0x24];

/// Keyboard extents in wave coordinates (from the effect notes).
pub const WAVE_MAX_X: u16 = 0x105c;
pub const WAVE_MAX_Y: u16 = 0x040d;

pub type Rgb = [u8; 3];

/// What every key does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyMode {
    Static(Rgb),
    /// Idle color, pressed color, how long the pressed color lasts (ms).
    Reactive(Rgb, Rgb, u16),
    /// Run effect with this id.
    Effect(u8),
}

pub fn key_entry(code: u8, mode: KeyMode) -> [u8; 12] {
    let (base, react, ms, id, m) = match mode {
        KeyMode::Static(c) => (c, [0; 3], 0, 0, 0x01),
        KeyMode::Reactive(c, r, ms) => (c, r, ms, 0, 0x08),
        KeyMode::Effect(id) => ([0; 3], [0; 3], 300, id, 0x00),
    };
    let [lo, hi] = ms.to_le_bytes();
    [base[0], base[1], base[2], react[0], react[1], react[2], lo, hi, id, m, 0, code]
}

pub fn key_packet(region: u8, keycodes: &[u8], mode: KeyMode) -> Vec<u8> {
    assert!(keycodes.len() <= KEYS_PER_REGION);
    let mut pkt = vec![0x0e, 0x00, region, 0x00];
    for &code in keycodes {
        pkt.extend_from_slice(&key_entry(code, mode));
    }
    pkt.resize(4 + 12 * KEYS_PER_REGION + 14, 0);
    // Static packets carry this trailer in msi-perkeyrgb; recorded effect presets don't.
    let trailer = if matches!(mode, KeyMode::Static(_)) { [0x08, 0x39] } else { [0, 0] };
    pkt.extend_from_slice(&trailer);
    debug_assert_eq!(pkt.len(), FEATURE_LEN);
    pkt
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wave {
    pub origin: (u16, u16),
    pub along_x: bool,
    pub along_y: bool,
    pub wavelength: u16,
    pub inward: bool,
}

impl Wave {
    /// No spatial offset: every key runs the effect in sync.
    pub const NONE: Wave =
        Wave { origin: (0, 0), along_x: false, along_y: false, wavelength: 0, inward: false };
}

/// One transition: per-tick change for r, g, b (in color*16 units), held for `ticks`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub delta: [i8; 3],
    pub ticks: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub start: Rgb,
    pub steps: Vec<Step>,
    pub wave: Wave,
}

pub fn effect_packet(id: u8, fx: &Effect) -> Vec<u8> {
    assert!(!fx.steps.is_empty() && fx.steps.len() <= MAX_STEPS);
    let mut pkt = vec![0u8; FEATURE_LEN];
    pkt[0] = 0x0b;
    for (i, s) in fx.steps.iter().enumerate() {
        let o = 2 + 8 * i;
        pkt[o] = if i == 0 { id } else { i as u8 };
        pkt[o + 2..o + 5].copy_from_slice(&s.delta.map(|d| d as u8));
        pkt[o + 6..o + 8].copy_from_slice(&s.ticks.to_le_bytes());
    }
    for (i, c) in fx.start.iter().enumerate() {
        pkt[0x84 + 2 * i..0x86 + 2 * i].copy_from_slice(&(*c as u16 * 16).to_le_bytes());
    }
    pkt[0x8a] = 0xff;
    let w = fx.wave;
    for (i, v) in [w.origin.0, w.origin.1, w.along_x as u16, w.along_y as u16, w.wavelength]
        .iter()
        .enumerate()
    {
        pkt[0x8c + 2 * i..0x8e + 2 * i].copy_from_slice(&v.to_le_bytes());
    }
    pkt[0x96] = fx.steps.len() as u8;
    let total: u32 = fx.steps.iter().map(|s| s.ticks as u32).sum();
    pkt[0x98..0x9a].copy_from_slice(&(total.min(u16::MAX as u32) as u16).to_le_bytes());
    pkt[0x9a] = w.inward as u8;
    pkt
}

pub fn refresh_packet() -> [u8; 64] {
    let mut p = [0u8; 64];
    p[0] = 0x09;
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// First 0x9b bytes of a SteelSeries Engine "rainbow" effect recorded on a GS65
    /// (msi-perkeyrgb presets/2.json, rainbow-split, effect 6): red blinks off and on.
    #[test]
    fn effect_packet_matches_recorded_preset() {
        let fx = Effect {
            start: [255, 0, 0],
            steps: vec![
                Step { delta: [-80, 0, 0], ticks: 0x33 },
                Step { delta: [0, 0, 0], ticks: 0xfd },
                Step { delta: [0x7b, 0, 0], ticks: 0x21 },
            ],
            wave: Wave {
                origin: (0x0e42, 0x0002),
                along_x: true,
                along_y: true,
                wavelength: 0x0156,
                inward: false,
            },
        };
        let p = effect_packet(6, &fx);
        let mut want = hex("0b 00 06 00 b0 00 00 00 33 00 01 00 00 00 00 00 fd 00 02 00 7b 00 00 00 21 00");
        want.resize(0x84, 0);
        want.extend(hex("f0 0f 00 00 00 00 ff 00 42 0e 02 00 01 00 01 00 56 01 03 00 51 01 00"));
        assert_eq!(&p[..want.len()], &want[..]);
        assert!(p[want.len()..].iter().all(|&b| b == 0));
    }

    #[test]
    fn key_entries_match_known_layouts() {
        assert_eq!(key_entry(4, KeyMode::Static([1, 2, 3])), [1, 2, 3, 0, 0, 0, 0, 0, 0, 1, 0, 4]);
        // Recorded preset entry: "00 00 00 00 00 00 2c 01 04 00 00 28"
        assert_eq!(key_entry(0x28, KeyMode::Effect(4)).to_vec(), hex("00 00 00 00 00 00 2c 01 04 00 00 28"));
        assert_eq!(
            key_entry(4, KeyMode::Reactive([1, 2, 3], [9, 8, 7], 500)),
            [1, 2, 3, 9, 8, 7, 0xf4, 0x01, 0, 8, 0, 4]
        );
    }

    #[test]
    fn key_packet_layout() {
        for region in REGIONS {
            let p = key_packet(region, &[4, 5, 6], KeyMode::Static([1, 2, 3]));
            assert_eq!(p.len(), FEATURE_LEN);
            assert_eq!(&p[..4], &[0x0e, 0, region, 0]);
            assert_eq!(&p[522..], &[0x08, 0x39]);
            let p = key_packet(region, &[4], KeyMode::Effect(0));
            assert_eq!(&p[522..], &[0, 0]);
        }
    }
}
