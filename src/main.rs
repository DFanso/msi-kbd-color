//! Backlight control for MSI laptops with a SteelSeries KLC keyboard (1038:1122).

mod anim;
mod hid;
mod protocol;

use std::fs;
use std::process::exit;

use anim::{Anim, Kind, DEFAULT_SPEED, DEFAULT_WIDTH};
use protocol::{effect_packet, key_packet, refresh_packet, KeyMode, Rgb, KEYS_PER_REGION, REGIONS};

const CONF: &str = "/etc/kbd-color.conf";

const USAGE: &str = "\
Usage:
  kbd-color RRGGBB                      one color on every key (or 'off')
  kbd-color RRGGBB --react RRGGBB [--ms N]
                                        keys flash the second color when pressed
  kbd-color wave    [--speed 1-10] [--width 1-10] [--reverse]
                                        rainbow sweeping across the keyboard
  kbd-color ripple  [--speed 1-10] [--width 1-10] [--reverse]
                                        rainbow rings spreading from the middle
  kbd-color cycle   [--speed 1-10]      whole keyboard fades through the rainbow
  kbd-color breathe RRGGBB [--speed 1-10]
                                        one color fading out and in
  kbd-color                             re-apply the setting saved in /etc/kbd-color.conf

  Put --save first to keep the setting across reboots and suspend (needs sudo), e.g.
    sudo kbd-color --save wave --speed 4";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Setting {
    Keys(KeyMode),
    Anim(Anim),
}

fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("kbd-color: {msg}");
    exit(1)
}

fn parse_color(value: &str) -> Rgb {
    let v = value.trim().trim_start_matches('#').to_ascii_lowercase();
    if v == "off" {
        return [0, 0, 0];
    }
    let byte = |i: usize| v.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok());
    match (v.len(), byte(0), byte(2), byte(4)) {
        (6, Some(r), Some(g), Some(b)) => [r, g, b],
        _ => die(format!("expected RRGGBB hex or 'off', got {value:?}")),
    }
}

fn hex(c: Rgb) -> String {
    format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn parse_num<T: std::str::FromStr>(flag: &str, v: Option<&String>) -> T {
    let v = v.unwrap_or_else(|| die(format!("{flag} needs a number")));
    v.parse().unwrap_or_else(|_| die(format!("bad {flag} value {v:?}")))
}

fn parse_setting(args: &[String]) -> Setting {
    let mut it = args.iter();
    let first = it.next().unwrap_or_else(|| die(format!("nothing to do\n\n{USAGE}")));
    let (mut react, mut ms, mut speed, mut width, mut reverse) =
        (None, 500u16, DEFAULT_SPEED, DEFAULT_WIDTH, false);
    let kind = match first.as_str() {
        "wave" => Some(Kind::Wave),
        "ripple" => Some(Kind::Ripple),
        "cycle" => Some(Kind::Cycle),
        "breathe" => {
            let c = it.next().unwrap_or_else(|| die("breathe needs a color"));
            Some(Kind::Breathe(parse_color(c)))
        }
        _ => None,
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--react" if kind.is_none() => {
                react = Some(parse_color(it.next().unwrap_or_else(|| die("--react needs a color"))))
            }
            "--ms" if kind.is_none() => ms = parse_num("--ms", it.next()),
            "--speed" if kind.is_some() => speed = parse_num("--speed", it.next()),
            "--width" if kind.is_some() => width = parse_num("--width", it.next()),
            "--reverse" if kind.is_some() => reverse = true,
            other => die(format!("unexpected argument {other:?}\n\n{USAGE}")),
        }
    }
    if !(1..=10).contains(&speed) || !(1..=10).contains(&width) {
        die("--speed and --width go from 1 to 10");
    }
    match kind {
        Some(kind) => Setting::Anim(Anim { kind, speed, width, reverse }),
        None => {
            let base = parse_color(first);
            Setting::Keys(match react {
                Some(r) => KeyMode::Reactive(base, r, ms),
                None => KeyMode::Static(base),
            })
        }
    }
}

/// Canonical form written to the config file; parse_setting reads it back.
fn to_args(s: Setting) -> String {
    match s {
        Setting::Keys(KeyMode::Static(c)) => hex(c),
        Setting::Keys(KeyMode::Reactive(c, r, ms)) => format!("{} --react {} --ms {ms}", hex(c), hex(r)),
        Setting::Keys(KeyMode::Effect(_)) => unreachable!(),
        Setting::Anim(a) => {
            let mut out = match a.kind {
                Kind::Wave => "wave".to_string(),
                Kind::Ripple => "ripple".to_string(),
                Kind::Cycle => "cycle".to_string(),
                Kind::Breathe(c) => format!("breathe {}", hex(c)),
            };
            out += &format!(" --speed {}", a.speed);
            if matches!(a.kind, Kind::Wave | Kind::Ripple) {
                out += &format!(" --width {}", a.width);
                if a.reverse {
                    out += " --reverse";
                }
            }
            out
        }
    }
}

fn apply(s: Setting) -> Result<(), String> {
    let mut kb = hid::Keyboard::open()?;
    let mode = match s {
        Setting::Keys(m) => m,
        Setting::Anim(a) => {
            kb.send_feature(&effect_packet(0, &a.effect()))?;
            KeyMode::Effect(0)
        }
    };
    let every_code: Vec<u8> = (1..=255).collect();
    for region in REGIONS {
        for chunk in every_code.chunks(KEYS_PER_REGION) {
            kb.send_feature(&key_packet(region, chunk, mode))?;
        }
    }
    kb.send_output(&refresh_packet())
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return;
    }
    let save = args.first().is_some_and(|a| a == "--save");
    if save {
        args.remove(0);
    }
    if args.is_empty() {
        if save {
            die("--save needs a setting");
        }
        let conf = fs::read_to_string(CONF)
            .unwrap_or_else(|e| die(format!("nothing given and cannot read {CONF}: {e}")));
        args = conf.split_whitespace().map(str::to_owned).collect();
    }
    let setting = parse_setting(&args);
    apply(setting).unwrap_or_else(|e| die(e));
    if save {
        fs::write(CONF, format!("{}\n", to_args(setting)))
            .unwrap_or_else(|e| die(format!("cannot write {CONF}: {e} (try sudo)")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn settings_round_trip_through_config() {
        for s in [
            "ff8000",
            "off --react #FFFFFF --ms 300",
            "wave",
            "wave --speed 3 --width 8 --reverse",
            "ripple --reverse",
            "cycle --speed 10",
            "breathe 00ff88 --speed 2",
        ] {
            let parsed = parse_setting(&args(s));
            assert_eq!(parse_setting(&args(&to_args(parsed))), parsed, "{s}");
        }
        assert_eq!(parse_setting(&args("#FF8000")), Setting::Keys(KeyMode::Static([255, 128, 0])));
    }
}
