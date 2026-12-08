#!/bin/sh
# Build first: cargo build --release
# Usage: sudo ./install.sh [RRGGBB]   (default color: ffffff)
set -e
cd "$(dirname "$0")"
[ -x target/release/kbd-color ] || { echo "run: cargo build --release" >&2; exit 1; }
install -Dm755 target/release/kbd-color /usr/local/bin/kbd-color
install -Dm644 70-kbd-color.rules /etc/udev/rules.d/70-kbd-color.rules
install -Dm644 kbd-color.service /etc/systemd/system/kbd-color.service
install -Dm755 kbd-color.sleep /usr/lib/systemd/system-sleep/kbd-color
/usr/local/bin/kbd-color --save "${1:-ffffff}"
systemctl daemon-reload
systemctl enable kbd-color.service
udevadm control --reload
udevadm trigger --subsystem-match=hidraw
echo "Installed. Color $(cat /etc/kbd-color.conf) saved; change it with: sudo kbd-color --save RRGGBB"
