#!/bin/sh
# Bring Kobo's own software (Nickel) up after Folio exits.
#
# Two situations, one script:
#  - Folio was started from Nickel's menu: Nickel was running and was killed by folio.sh.
#  - Folio was started at boot by the boot gate: Nickel has not run since power-on, and the
#    last lines of rcS (hindenburg + nickel) were skipped.
# Either way we run as a descendant of rcS or of Nickel, so the environment rcS exported
# (PLATFORM, PRODUCT, INTERFACE, WIFI_MODULE, NICKEL_HOME, LANG, DBUS_SESSION_BUS_ADDRESS,
# QT_GSTREAMER_*) is already ours; the defaults below only matter if this script is run by hand.

# Tell the boot gate's safety net (device/boot/boot-gate.sh) that Nickel was handed over, so it
# does not start a second copy. /tmp is tmpfs, so the marker never survives a reboot.
: > /tmp/folio-nickel-started

# Same PATH as rcS.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH
export PATH
export LD_LIBRARY_PATH=/usr/local/Kobo
: "${NICKEL_HOME:=/mnt/onboard/.kobo}"
: "${LANG:=en_US.UTF-8}"
export NICKEL_HOME LANG
[ -n "$DBUS_SESSION_BUS_ADDRESS" ] || echo "nickel.sh: warning: DBUS_SESSION_BUS_ADDRESS is not set" >&2

# rcS removes this just before starting Nickel (a leftover freeze marker from a crashed run).
rm -f /mnt/onboard/.kobo/sickel_frozen

# Nickel's animation: Nickel kills it itself once it is up. Only start it if it is not running
# (at boot, rcS's copy may still be going).
pidof on-animator.sh > /dev/null 2>&1 || ( /etc/init.d/on-animator.sh ) &

# Nickel expects Wi-Fi to be down when it starts.
killall -q udhcpc default.script dhcpcd-dbus dhcpcd
if [ -n "$INTERFACE" ] && [ -e "/sys/class/net/$INTERFACE" ]; then
    wpa_cli -i "$INTERFACE" terminate > /dev/null 2>&1
    ifconfig "$INTERFACE" down
    sleep 0.2
fi
[ -e /dev/wmtWifi ] && echo 0 > /dev/wmtWifi

# udev scripts write hardware events to this FIFO for Nickel to read; rcS creates it.
[ -p /tmp/nickel-hardware-status ] || mkfifo /tmp/nickel-hardware-status

cd /
/usr/local/Kobo/hindenburg &
LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
udevadm trigger &
