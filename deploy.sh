#!/bin/sh
# Build for the Kobo and copy onto the device over USB.
#   deploy.sh        production build: no diagnostic logging
#   deploy.sh --dev  development build: logs to .adds/folio/folio.log
set -e
case "${1:-}" in
    --dev) FEATURES="--features dev"; KIND="development (logging)" ;;
    "") FEATURES=""; KIND="production (no logging)" ;;
    *) echo "usage: $0 [--dev]"; exit 2 ;;
esac
cd "$(dirname "$0")"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
K=/Volumes/KOBOeReader
[ -d "$K/.adds" ] || { echo "Kobo not mounted at $K"; exit 1; }
cargo build --release $FEATURES
export COPYFILE_DISABLE=1
F="$K/.adds/folio"
mkdir -p "$F"
cp -X target/armv7-unknown-linux-musleabihf/release/folio "$F/folio"
cp -X device/folio.sh device/nickel.sh device/usb-enable.sh device/usb-disable.sh "$F/"
# Wi-Fi transfer is parked: Folio shows its Wi-Fi button only when these are on the device.
# Opt in with FOLIO_WIFI=1; without it, ones already on the device are left alone.
if [ "${FOLIO_WIFI:-}" = 1 ]; then
    cp -X device/wifi-enable.sh device/wifi-disable.sh "$F/"
else
    echo "Wi-Fi scripts not installed (set FOLIO_WIFI=1 to install them)."
fi
# Boot gate, installer and uninstaller (folio.sh runs them from here when a flag file asks).
mkdir -p "$F/boot"
cp -X device/boot/* "$F/boot/"
# NickelMenu entry, only where NickelMenu is installed (the boot gate does not need it).
[ -d "$K/.adds/nm" ] && cp -X device/nm-folio "$K/.adds/nm/folio"
# Candidate reading fonts, selectable inside Folio.
mkdir -p "$F/fonts"
cp -RX device/fonts/ "$F/fonts/"
find "$F/fonts" -name '._*' -delete
# Leftovers from the dropped Wi-Fi shell experiment.
rm -f "$F/ssh.sh" "$F/ssh.log" "$F/authorized_keys" "$K/.adds/koreader/settings/SSH/authorized_keys"
rm -f "$F"/._* "$F"/boot/._* "$K/.adds/nm/._folio"
sync
echo "Deployed a $KIND build. Eject the Kobo; Folio restarts into the new build by itself. Eject the Kobo on the computer; do not tap Disconnect."
