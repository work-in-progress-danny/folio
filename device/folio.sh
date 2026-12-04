#!/bin/sh
# Folio launcher (run from NickelMenu): stop Kobo's software, run Folio
# full-screen, then bring Kobo's software back when Folio exits.
D=/mnt/onboard/.adds/folio
cd "$D" || exit 1

# Safety net while Folio is young: if it is still running after this many
# seconds, kill it so the device always returns to Nickel. 0 disables.
WATCHDOG_SECS=0

[ -e folio.log ] && [ "$(stat -c '%s' folio.log)" -gt 262144 ] && mv folio.log folio.old.log
echo "=== launch $(date)" >> folio.log

# One-off hardware survey for the sleep / light / battery work (remove later).
if [ ! -e probe2.log ]; then
    {
        echo "=== /sys/power";            ls -l /sys/power; for f in /sys/power/*; do [ -f "$f" ] && echo "$f: $(cat "$f" 2>&1)"; done
        echo "=== backlight";             ls -l /sys/class/backlight/ 2>&1
        for d in /sys/class/backlight/*; do echo "-- $d"; ls "$d"; for f in brightness actual_brightness max_brightness color; do [ -e "$d/$f" ] && echo "$f: $(cat "$d/$f" 2>&1)"; done; done
        echo "=== leds";                  ls /sys/class/leds/ 2>&1
        echo "=== power_supply";          ls /sys/class/power_supply/ 2>&1
        for d in /sys/class/power_supply/*; do echo "-- $d"; cat "$d/uevent" 2>&1; done
        echo "=== rtc";                   ls /sys/class/rtc/ 2>&1; cat /sys/class/rtc/rtc0/wakealarm 2>&1; date; hwclock 2>&1
        echo "=== input by-path";         ls -l /dev/input/by-path 2>&1
        echo "=== ntx / hall";            ls /sys/devices/platform/ 2>&1 | head -80
        echo "=== rcS";                   cat /etc/init.d/rcS 2>&1
        echo "=== inittab";               cat /etc/inittab 2>&1
        echo "=== init.d";                ls -l /etc/init.d/ 2>&1
        echo "=== usb gadget";            ls /sys/kernel/config/usb_gadget/ 2>&1; ls /sys/class/udc/ 2>&1; lsmod 2>&1; ls /drivers/*/usb/gadget 2>&1; ls /drivers/* 2>&1 | head -60
        echo "=== partitions";            cat /proc/partitions; cat /proc/cmdline
        echo "=== busybox applets";       busybox 2>&1 | tail -40
    } > probe2.log 2>&1
fi

sync
killall -TERM nickel hindenburg sickel fickel adobehost foxitpdf iink dhcpcd-dbus dhcpcd fmon > /dev/null 2>&1
sleep 1

if [ "$WATCHDOG_SECS" -gt 0 ]; then
    ( sleep "$WATCHDOG_SECS"; killall -TERM folio 2>/dev/null ) &
    WATCHDOG_PID=$!
fi

LIBC_FATAL_STDERR_=1 ./folio "$@" >> folio.log 2>&1
echo "=== folio exited with $?" >> folio.log

[ -n "$WATCHDOG_PID" ] && kill "$WATCHDOG_PID" 2>/dev/null
sync

exec ./nickel.sh
