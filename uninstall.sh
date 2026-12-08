#!/bin/sh
set -e
systemctl disable kbd-color.service || true
rm -f /usr/local/bin/kbd-color /etc/udev/rules.d/70-kbd-color.rules \
      /etc/systemd/system/kbd-color.service /usr/lib/systemd/system-sleep/kbd-color /etc/kbd-color.conf
systemctl daemon-reload
udevadm control --reload
