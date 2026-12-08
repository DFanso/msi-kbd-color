//! Firmware animations built from 0x0b effect packets. Once uploaded, the keyboard runs
//! them by itself: no daemon, no CPU use.

use crate::protocol::{Effect, Rgb, Step, Wave, WAVE_MAX_X, WAVE_MAX_Y};

/// A full 0 -> 255 swing in the firmware's color*16 units.
const FULL: u16 = 255 * 16;

/// Per-tick delta for speed 1..=10. Each divides 4080 exactly, so a step of
/// `FULL / delta` ticks lands precisely on the target color (no drift).
/// Speed 10 (80/tick, 51 ticks) is what SteelSeries Engine's own rainbow uses.
const SPEED_DELTA: [u16; 10] = [5, 8, 12, 16, 24, 30, 40, 51, 68, 80];

pub const DEFAULT_SPEED: u8 = 6;
pub const DEFAULT_WIDTH: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Rainbow sweeping across the keyboard.
    Wave,
    /// Rainbow rings spreading out from the middle.
    Ripple,
    /// Whole keyboard fades through the rainbow together.
    Cycle,
    /// One color fading out and back in.
    Breathe(Rgb),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anim {
    pub kind: Kind,
    /// 1 (slow) ..= 10 (fast)
    pub speed: u8,
    /// 1 (narrow bands) ..= 10 (wide bands); only for wave/ripple
    pub width: u8,
    /// Run the wave in the other direction (right-to-left / inward)
    pub reverse: bool,
}

fn step_size(speed: u8) -> (i8, u16) {
    let d = SPEED_DELTA[(speed.clamp(1, 10) - 1) as usize];
    (d as i8, FULL / d)
}

fn wavelength(width: u8) -> u16 {
    // Notes give 0x1f .. 0x3e9 as the range SteelSeries Engine uses.
    let w = width.clamp(1, 10) as u16;
    0x1f + (0x3e9 - 0x1f) * (w - 1) / 9
}

fn rainbow_steps(speed: u8) -> Vec<Step> {
    let (d, t) = step_size(speed);
    // Red -> yellow -> green -> cyan -> blue -> magenta -> red
    [[0, d, 0], [-d, 0, 0], [0, 0, d], [0, -d, 0], [d, 0, 0], [0, 0, -d]]
        .into_iter()
        .map(|delta| Step { delta, ticks: t })
        .collect()
}

fn breathe_steps(color: Rgb, speed: u8) -> Vec<Step> {
    let (_, t) = step_size(speed);
    // Same duration for every channel so they all reach black together.
    let down = color.map(|c| -(((c as u32 * 16 + t as u32 / 2) / t as u32) as i8));
    let up = down.map(|d| -d);
    vec![
        Step { delta: down, ticks: t },
        Step { delta: [0; 3], ticks: t / 3 },
        Step { delta: up, ticks: t },
        Step { delta: [0; 3], ticks: t / 3 },
    ]
}

impl Anim {
    pub fn effect(&self) -> Effect {
        let wl = wavelength(self.width);
        match self.kind {
            Kind::Wave => Effect {
                start: [255, 0, 0],
                steps: rainbow_steps(self.speed),
                wave: Wave {
                    origin: (if self.reverse { WAVE_MAX_X } else { 0 }, WAVE_MAX_Y / 2),
                    along_x: true,
                    along_y: false,
                    wavelength: wl,
                    inward: false,
                },
            },
            Kind::Ripple => Effect {
                start: [255, 0, 0],
                steps: rainbow_steps(self.speed),
                wave: Wave {
                    origin: (WAVE_MAX_X / 2, WAVE_MAX_Y / 2),
                    along_x: true,
                    along_y: true,
                    wavelength: wl,
                    inward: self.reverse,
                },
            },
            Kind::Cycle => Effect {
                start: [255, 0, 0],
                steps: rainbow_steps(self.speed),
                wave: Wave::NONE,
            },
            Kind::Breathe(c) => Effect {
                start: c,
                steps: breathe_steps(c, self.speed),
                wave: Wave::NONE,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sum of delta*ticks per channel must bring the color back where it started,
    /// or the animation drifts every loop.
    fn net_change(fx: &Effect) -> [i32; 3] {
        let mut n = [0i32; 3];
        for s in &fx.steps {
            for c in 0..3 {
                n[c] += s.delta[c] as i32 * s.ticks as i32;
            }
        }
        n
    }

    #[test]
    fn rainbow_closes_loop_and_hits_exact_colors() {
        for speed in 1..=10 {
            let fx = Anim { kind: Kind::Wave, speed, width: 5, reverse: false }.effect();
            assert_eq!(net_change(&fx), [0, 0, 0]);
            let s = &fx.steps[0];
            assert_eq!(s.delta[1] as i32 * s.ticks as i32, 4080, "speed {speed}");
        }
    }

    #[test]
    fn breathe_closes_loop_and_stays_in_range() {
        for speed in 1..=10 {
            for c in [[255, 0, 0], [12, 200, 77], [255, 255, 255]] {
                let fx = Anim { kind: Kind::Breathe(c), speed, width: 5, reverse: false }.effect();
                assert_eq!(net_change(&fx), [0, 0, 0]);
                // fading down must not overshoot below zero by more than one tick's rounding
                for ch in 0..3 {
                    let low = c[ch] as i32 * 16 + fx.steps[0].delta[ch] as i32 * fx.steps[0].ticks as i32;
                    assert!(low.abs() <= fx.steps[0].ticks as i32, "{c:?} speed {speed}: {low}");
                }
            }
        }
    }

    #[test]
    fn wavelength_range() {
        assert_eq!(wavelength(1), 0x1f);
        assert_eq!(wavelength(10), 0x3e9);
    }
}
