# msi-kbd-color

Backlight control on Linux for MSI laptops with a **SteelSeries KLC** per-key RGB keyboard
(USB `1038:1122`, e.g. GL65 Leopard, GS65, GE63/GE73, ...). One small Rust binary, no dependencies.

- one color on every key
- reactive mode: keys flash a color when pressed
- firmware animations: rainbow **wave**, **ripple**, **cycle** and **breathe**. They are uploaded
  once and the keyboard runs them by itself, so there is no daemon and no CPU use.
- the saved setting is re-applied on boot, resume and replug (udev + systemd)

Tested on an MSI GL65 Leopard 10SDK.

## Install

```sh
cargo build --release
sudo ./install.sh ff0000        # installs and saves an initial color
```

This installs `/usr/local/bin/kbd-color`, a udev rule (lets the logged-in user access the
keyboard and re-applies the saved setting when it appears), a systemd service and a
suspend/resume hook. `sudo ./uninstall.sh` removes everything.

## Usage

```sh
kbd-color 00aaff                          # one color ('off' turns the backlight off)
kbd-color 000000 --react ff0000 --ms 500  # keys flash red when pressed
kbd-color wave --speed 4 --width 7        # rainbow sweeping across (--reverse for right-to-left)
kbd-color ripple                          # rainbow rings from the middle (--reverse for inward)
kbd-color cycle --speed 3                 # whole keyboard fades through the rainbow
kbd-color breathe 00ff00                  # one color fading out and in

sudo kbd-color --save wave --speed 4      # keep it across reboots/suspend
```

`--speed` and `--width` go from 1 to 10.

## How it works

The keyboard's vendor HID interface (usage page `0xFFC0`) takes 524-byte feature reports:

- `0x0e` sets what each key does in a region: a static color, reactive, or "run effect N"
- `0x0b` defines an effect: up to 16 color transitions plus wave origin, direction and wavelength
- a 64-byte `0x09` output report applies it all

See [`src/protocol.rs`](src/protocol.rs) for the byte layouts. The effect encoder is tested
byte-for-byte against a packet recorded from SteelSeries Engine.

Notes from building this:

- The controller silently drops feature reports that arrive too quickly, so the tool waits
  20 ms after each one. You can override that with `KBD_COLOR_GAP_MS`.
- The per-region key lists in earlier tools miss keys on some models. The firmware ignores
  codes that don't exist in a region, so this tool sends every key code to every region.

## Credits

The protocol was reverse engineered by [msi-perkeyrgb](https://github.com/Askannz/msi-perkeyrgb)
(Askannz), with the effect packet documentation by TauAkiou. This project re-implements it in
Rust and adds the animation builders.

## License

MIT
