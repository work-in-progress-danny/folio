#!/bin/sh
# Bring Kobo's own software (Nickel) back after Folio exits.
export LD_LIBRARY_PATH=/usr/local/Kobo

( /etc/init.d/on-animator.sh ) &

# Nickel expects Wi-Fi to be down when it starts.
killall -q udhcpc default.script dhcpcd-dbus dhcpcd
if [ -n "$INTERFACE" ] && [ -e "/sys/class/net/$INTERFACE" ]; then
    wpa_cli -i "$INTERFACE" terminate > /dev/null 2>&1
    ifconfig "$INTERFACE" down
    sleep 0.2
fi
[ -e /dev/wmtWifi ] && echo 0 > /dev/wmtWifi

cd /
/usr/local/Kobo/hindenburg &
LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
udevadm trigger &
