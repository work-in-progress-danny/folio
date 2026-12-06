#!/bin/sh
# Folio launcher. Two ways in:
#  - from NickelMenu (Nickel running): stop Nickel, run Folio full-screen, bring Nickel back.
#  - with --boot, from /usr/local/folio/boot-gate.sh at power-on (Nickel never started): stop the
#    boot animation, run Folio, then start Nickel.
# Either way, ANY exit of Folio ends by handing over to nickel.sh. That is the safety net.

# What to do once Folio has exited: after_exit RC BOOT CRASHES MOUNTED prints one of
#   clean     0 or 42: Folio ended by itself
#   poweroff  44
#   reload    43
#   relaunch  a crash (any other status) during a boot launch, fewer than 3 crashes so far
#             this boot, and /mnt/onboard mounted: start Folio again
#   kobo      a crash that may not be relaunched: hand over to Kobo's software
# BOOT is 0 or 1, CRASHES the relaunches already done since power-on, MOUNTED 0 or 1.
# tests/folio_sh_test.sh sources this file with FOLIO_SH_SOURCE_ONLY=1 to test it.
MAX_RELAUNCH=3
after_exit() {
    case $1 in
        0 | 42) echo clean ;;
        44) echo poweroff ;;
        43) echo reload ;;
        *)
            if [ "$2" = 1 ] && [ "$3" -lt "$MAX_RELAUNCH" ] && [ "$4" = 1 ]; then
                echo relaunch
            else
                echo kobo
            fi
            ;;
    esac
}
[ -n "$FOLIO_SH_SOURCE_ONLY" ] && return 0

D=/mnt/onboard/.adds/folio
R=/tmp/folio
# Crash relaunches done since power-on. In tmpfs outside $R, so it survives the exec and is
# gone after a real restart.
CRASH_FILE=/tmp/folio-crashes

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

# Take --boot out of the arguments; everything else goes to the binary untouched.
BOOT=0
# --reloaded: we were restarted by ourselves after a new build arrived over USB (see RC 43).
RELOADED=0
N=$#
while [ "$N" -gt 0 ]; do
    A=$1
    shift
    N=$((N - 1))
    case "$A" in
        --boot) BOOT=1 ;;
        --reloaded) RELOADED=1 ;;
        *) set -- "$@" "$A" ;;
    esac
done

cd "$D" || exit 1

# Safety net while Folio is young: if it is still running after this many
# seconds, kill it so the device always returns to Nickel. 0 disables.
WATCHDOG_SECS=0

[ -e folio.log ] && [ "$(stat -c '%s' folio.log)" -gt 262144 ] && mv folio.log folio.old.log
# While running, the log is in tmpfs; it is appended to folio.log after remount and on exit.
LOG="$R/folio.log"
[ -s "$LOG" ] && cat "$LOG" >> folio.log
: > "$LOG"
echo "=== launch $(date) boot=$BOOT" >> "$LOG"
export FOLIO_LOG_SRC="$LOG" FOLIO_LOG_DEST="$D/folio.log"

# Install / uninstall of the boot gate, triggered by an empty flag file made over USB. Menu
# launches only, and before Nickel is killed so the screen still works if anything goes wrong.
# The flag is deleted whatever the outcome, so a failure never repeats on every launch.
run_boot_job() {
    JOB=$1
    FLAG="$D/$JOB"
    [ -e "$FLAG" ] || return 0
    OUT="$R/$JOB.out"
    echo "=== $JOB requested $(date)" >> "$LOG"
    mkdir -p "$R/boot"
    if cp "$D"/boot/*.sh "$R/boot/" 2>> "$LOG"; then
        sh "$R/boot/$JOB.sh" > "$OUT" 2>&1
        echo "=== $JOB.sh exited with $?" >> "$OUT"
    else
        echo "$JOB: could not copy $D/boot/*.sh to $R/boot" > "$OUT"
    fi
    cat "$OUT" >> "$LOG"
    cat "$OUT" >> "$D/boot-install.log"
    rm -f "$FLAG"
}
if [ "$BOOT" = 0 ]; then
    run_boot_job install-boot
    run_boot_job uninstall-boot
fi

sync
killall -TERM nickel hindenburg sickel fickel adobehost foxitpdf iink dhcpcd-dbus dhcpcd fmon > /dev/null 2>&1
if [ "$BOOT" = 1 ]; then
    # rcS started the boot animation and only Nickel stops it. Kill it before Folio draws, or
    # it keeps drawing over us. Same as Nickel does (SIGKILL, by script name); a showpic it
    # already started finishes within a fraction of a second.
    killall -KILL on-animator.sh > /dev/null 2>&1
    usleep 300000
else
    sleep 1
fi

# Wi-Fi off. Kobo's software leaves the radio powered, and the driver then holds a kernel
# wake lock ("WLAN") that makes every suspend return at once: the device cannot sleep. Folio
# never uses the network. Same steps as KOReader's disable-wifi.sh for this platform.
killall -q -TERM udhcpc default.script dhcpcd-dbus dhcpcd wpa_supplicant
WIF=${INTERFACE:-wlan0}
if [ -e "/sys/class/net/$WIF" ]; then
    wpa_cli -i "$WIF" terminate > /dev/null 2>&1
    ifconfig "$WIF" down >> "$LOG" 2>&1
fi
if [ -e /dev/wmtWifi ]; then
    echo 0 > /dev/wmtWifi 2>> "$LOG" && echo "=== wifi powered off" >> "$LOG"
fi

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
# The Wi-Fi transfer scripts are copied separately: if they are missing or the copy fails, the
# copy above (folio + USB scripts, whose fallback is to disable USB transfer) is unaffected.
if [ "$RUN" = "$R" ]; then
    if cp "$D/wifi-enable.sh" "$D/wifi-disable.sh" "$R/" 2>> "$LOG"; then
        chmod 755 "$R/wifi-enable.sh" "$R/wifi-disable.sh"
    else
        echo "=== wifi scripts not copied to $R" >> "$LOG"
    fi
fi
cd "$RUN" || exit 1

[ "$BOOT" = 1 ] && set -- --boot "$@"
[ "$RELOADED" = 1 ] && set -- --reloaded "$@"
LIBC_FATAL_STDERR_=1 "$RUN/folio" --root /mnt/onboard --state-dir "$D" --fonts-dir "$D/fonts" "$@" >> "$LOG" 2>&1
RC=$?
echo "=== folio exited with $RC" >> "$LOG"

[ -n "$WATCHDOG_PID" ] && kill "$WATCHDOG_PID" 2>/dev/null

# If Folio died while the partition was exported, take the export down first.
if ! grep -q ' /mnt/onboard ' /proc/mounts && [ -e "$R/usb-disable.sh" ]; then
    echo "=== /mnt/onboard not mounted at exit, running usb-disable.sh" >> "$LOG"
    sh "$R/usb-disable.sh" >> "$LOG" 2>&1
fi

# If Folio died during a Wi-Fi transfer session the radio is still on. wifi-disable.sh is
# idempotent, so run it on every exit.
if [ -e "$RUN/wifi-disable.sh" ]; then
    echo "=== running wifi-disable.sh" >> "$LOG"
    sh "$RUN/wifi-disable.sh" >> "$LOG" 2>&1
fi

# Folio ended by itself (0 = Kobo button, 42 = finger held at boot), so this boot reached
# Kobo's software: it was not a crash or hang loop. Clear the gate's counter (the gate counts
# an attempt before launching; only a hang or crash before this point should leave it set).
# 44 counts too: a power-off (button held, long sleep, empty battery) is deliberate, and two of
# them soon after boot must not look like two failed starts.
if [ "$BOOT" = 1 ] && { [ "$RC" = 0 ] || [ "$RC" = 42 ] || [ "$RC" = 44 ]; }; then
    echo "=== boot: clean exit, clearing boot-count" >> "$LOG"
    echo 0 > "$D/boot-count.tmp" && mv "$D/boot-count.tmp" "$D/boot-count"
fi

# Append the log to the partition (it is mounted again by now).
cd "$D" || exit 1
cat "$LOG" >> folio.log && : > "$LOG"
sync

CRASHES=0
[ -r "$CRASH_FILE" ] && read -r CRASHES < "$CRASH_FILE"
case "$CRASHES" in '' | *[!0-9]*) CRASHES=0 ;; esac
[ "${#CRASHES}" -gt 3 ] && CRASHES=999
MOUNTED=0
grep -q ' /mnt/onboard ' /proc/mounts && MOUNTED=1
ACTION=$(after_exit "$RC" "$BOOT" "$CRASHES" "$MOUNTED")

# 44 = Folio slept past its power-off deadline and drew the "Powered off" screen. Shut down
# and never fall through to Kobo's software while the system goes down (block after a successful
# poweroff). If poweroff is missing or fails and we are still running 30 s later, carry on to the
# normal hand-over below.
if [ "$ACTION" = poweroff ]; then
    echo "=== powering off" >> folio.log
    sync
    # Leave the partition before the system goes down. Kobo's rcS runs dosfsck on it at every
    # boot and offers a factory reset if the check keeps failing, so it must never be left
    # mounted with this shell's working directory and an open log on it while power is cut.
    # From here on nothing is written to it: poweroff's output goes to tmpfs.
    cd /
    i=0
    while grep -q ' /mnt/onboard ' /proc/mounts && [ "$i" -lt 3 ]; do
        umount /mnt/onboard >> "$LOG" 2>&1 && break
        i=$((i + 1))
        sleep 1
    done
    # Still mounted (something holds it): at least stop all writes to it.
    grep -q ' /mnt/onboard ' /proc/mounts && mount -o remount,ro /mnt/onboard >> "$LOG" 2>&1
    sync
    if poweroff >> "$LOG" 2>&1; then
        while :; do sleep 60; done
    fi
    sleep 30
    # poweroff failed: put the partition back for the hand-over below.
    grep -q ' /mnt/onboard ' /proc/mounts || [ ! -e "$R/usb-disable.sh" ] || sh "$R/usb-disable.sh" >> "$LOG" 2>&1
    mount -o remount,rw /mnt/onboard >> "$LOG" 2>&1
    cd "$D" || exit 1
    echo "=== poweroff failed and still running, handing over to Kobo's software" >> folio.log
fi

# 43 = Folio found a new build on the partition after USB transfer. Start again from the
# partition's copy of this script, so a new launcher is picked up too. If the new build is
# broken it exits with something else and we fall through to Kobo's software as usual.
if [ "$ACTION" = reload ] && [ -s "$D/folio.sh" ] && [ -s "$D/folio" ]; then
    echo "=== reloading into the new build" >> folio.log
    cd /
    if [ "$BOOT" = 1 ]; then
        exec /bin/sh "$D/folio.sh" --boot --reloaded
    else
        exec /bin/sh "$D/folio.sh" --reloaded
    fi
fi

# A crash during a boot launch: start Folio again rather than land in Kobo's software, at most
# 3 times since power-on (the counter is only reset by a restart). boot-count is not touched
# here: only the boot gate raises it, so relaunches do not use up its two-attempt allowance.
# --reloaded makes Folio skip its boot-time held-finger check.
if [ "$BOOT" = 1 ] && [ "$ACTION" = relaunch ]; then
    CRASHES=$((CRASHES + 1))
    echo "=== folio crashed with status $RC, relaunch $CRASHES of $MAX_RELAUNCH" >> folio.log
    echo "$CRASHES" > "$CRASH_FILE"
    sleep 1
    cd /
    exec /bin/sh "$D/folio.sh" --boot --reloaded
fi
if [ "$BOOT" = 1 ] && [ "$ACTION" = kobo ]; then
    if [ "$CRASHES" -ge "$MAX_RELAUNCH" ]; then
        echo "=== folio crashed $MAX_RELAUNCH times since boot, handing over to Kobo's software" >> folio.log
    elif [ "$MOUNTED" != 1 ]; then
        echo "=== folio crashed with status $RC, /mnt/onboard not mounted, handing over to Kobo's software" >> folio.log
    fi
fi

exec ./nickel.sh
