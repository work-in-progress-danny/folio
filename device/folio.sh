#!/bin/sh
# Folio launcher (run from NickelMenu): stop Kobo's software, run Folio
# full-screen, then bring Kobo's software back when Folio exits.
D=/mnt/onboard/.adds/folio
R=/tmp/folio

# Folio must not hold /mnt/onboard busy: USB transfer mode unmounts that partition. So this
# script re-runs itself from tmpfs (a shell keeps its script file open), and Folio, its USB
# scripts and its log live in /tmp/folio while it runs. Fonts, state and books are only
# touched by path, never held open.
if [ "$0" != "$R/folio.sh" ]; then
    mkdir -p "$R" || exit 1
    cp "$D/folio.sh" "$R/folio.sh" || exit 1
    chmod 755 "$R/folio.sh"
    exec "$R/folio.sh" "$@"
fi

cd "$D" || exit 1

# Safety net while Folio is young: if it is still running after this many
# seconds, kill it so the device always returns to Nickel. 0 disables.
WATCHDOG_SECS=0

[ -e folio.log ] && [ "$(stat -c '%s' folio.log)" -gt 262144 ] && mv folio.log folio.old.log
# While running, the log is in tmpfs; it is appended to folio.log after remount and on exit.
LOG="$R/folio.log"
[ -s "$LOG" ] && cat "$LOG" >> folio.log
: > "$LOG"
echo "=== launch $(date)" >> "$LOG"
export FOLIO_LOG_SRC="$LOG" FOLIO_LOG_DEST="$D/folio.log"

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
        echo "=== watchdog";              ls -l /dev/watchdog* 2>&1; for p in /proc/[0-9]*; do ls -l "$p/fd" 2>/dev/null | grep -q watchdog && echo "watchdog open by $p $(cat "$p/cmdline" | tr '\0' ' ')"; done
        echo "=== rcK";                   cat /etc/init.d/rcK 2>&1
        echo "=== other init scripts";    for f in /etc/init.d/*; do case "$f" in */rcS|*/rcK) ;; *) echo "##### $f"; cat "$f" 2>&1;; esac; done
        echo "=== kobo launchers";        for f in /usr/local/Kobo/*.sh /sbin/kobo_getty.sh; do echo "##### $f"; cat "$f" 2>&1; done
        echo "=== udev rules";            ls -l /etc/udev/rules.d/ /lib/udev/rules.d/ 2>&1; for f in /etc/udev/rules.d/*; do echo "##### $f"; cat "$f" 2>&1; done
        echo "=== udev helper scripts";   ls -l /lib/udev/ /usr/local/Kobo/udev/ 2>&1; for f in /usr/local/Kobo/udev/*; do echo "##### $f"; cat "$f" 2>&1; done
        echo "=== boot counters / env";   ls /sbin /usr/sbin /usr/bin /bin 2>&1 | grep -iE "boot|fw_|ntx|hwconfig|recovery"; fw_printenv 2>&1 | head -60
        echo "=== rootfs space";          df -h 2>&1; ls -la / /usr/local /usr/local/Kobo 2>&1 | head -120
        echo "=== ssh flag";              ls -la /mnt/onboard/.kobo/ssh-* /etc/dropbear /usr/sbin/dropbear /usr/bin/dropbear* 2>&1
        echo "=== localtime";             ls -l /etc/localtime 2>&1; echo "TZ=$TZ"
        echo "=== hardware status fifo";  ls -l /tmp/nickel-hardware-status /tmp 2>&1
    } > probe2.log 2>&1
fi

sync
killall -TERM nickel hindenburg sickel fickel adobehost foxitpdf iink dhcpcd-dbus dhcpcd fmon > /dev/null 2>&1
sleep 1

if [ "$WATCHDOG_SECS" -gt 0 ]; then
    ( sleep "$WATCHDOG_SECS"; killall -TERM folio 2>/dev/null ) &
    WATCHDOG_PID=$!
fi

# Run from tmpfs, with the working directory outside /mnt/onboard. If the copy fails (tmpfs
# full), run in place: everything works except USB transfer, which then fails cleanly.
RUN="$D"
if cp "$D/folio" "$D/usb-enable.sh" "$D/usb-disable.sh" "$R/" 2>> "$LOG"; then
    chmod 755 "$R/folio"
    RUN="$R"
else
    echo "=== copy to $R failed, running from $D" >> "$LOG"
fi
cd "$RUN" || exit 1

LIBC_FATAL_STDERR_=1 "$RUN/folio" --root /mnt/onboard --state-dir "$D" --fonts-dir "$D/fonts" "$@" >> "$LOG" 2>&1
echo "=== folio exited with $?" >> "$LOG"

[ -n "$WATCHDOG_PID" ] && kill "$WATCHDOG_PID" 2>/dev/null

# If Folio died while the partition was exported, take the export down first.
if ! grep -q ' /mnt/onboard ' /proc/mounts && [ -e "$R/usb-disable.sh" ]; then
    echo "=== /mnt/onboard not mounted at exit, running usb-disable.sh" >> "$LOG"
    sh "$R/usb-disable.sh" >> "$LOG" 2>&1
fi

# Append the log to the partition (it is mounted again by now).
cd "$D" || exit 1
cat "$LOG" >> folio.log && : > "$LOG"
sync

exec ./nickel.sh
