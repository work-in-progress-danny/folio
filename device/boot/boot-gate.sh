#!/bin/sh
# Boot gate: installed as /usr/local/folio/boot-gate.sh (root filesystem) and called from the
# patched rcS in place of the lines that start hindenburg and nickel:
#
#   if [ -x /usr/local/folio/boot-gate.sh ] && /usr/local/folio/boot-gate.sh; then : ; else
#       <start hindenburg and nickel>; fi
#
# Exit 0 = "Folio is taking over, do NOT start Nickel". Exit non-zero = "start Nickel as usual".
# Every doubt exits 1. It must never wait on anything: it only tests files, bumps a counter
# and starts folio.sh in the background.
D=/mnt/onboard/.adds/folio
LOG=/tmp/folio-boot.log

# Say why we are not taking over: in tmpfs (always works) and on the partition (best effort,
# so the reason can be read over USB).
stock() {
    MSG="boot-gate: $* -> starting Kobo ($(date))"
    echo "$MSG" >> "$LOG"
    [ -d "$D" ] && { echo "$MSG" > "$D/boot-fallback.txt"; } 2>/dev/null
    exit 1
}

# 1. /mnt/onboard is mounted by rcS long before this; if not, something is wrong.
grep -q ' /mnt/onboard ' /proc/mounts || stock "/mnt/onboard is not mounted"

# Best effort: keep what reset-guard.sh decided at this boot (it ran before the partition was
# mounted, so it wrote to tmpfs) where it can be read over USB. Changes no decision below.
[ -f /tmp/folio-reset-guard.log ] && [ -d "$D" ] && { cp /tmp/folio-reset-guard.log "$D/reset-guard.txt"; } 2>/dev/null

# 2. Permanent opt-out, creatable over USB.
[ -e "$D/boot-stock" ] && stock "$D/boot-stock exists"

# 3. Folio must be there (-s: exists and not empty).
[ -s "$D/folio" ] || stock "$D/folio missing or empty"
[ -s "$D/folio.sh" ] || stock "$D/folio.sh missing or empty"

# 4. Crash / hang loop guard. The count goes up before every attempt. Folio sets it back to 0
# once it has run healthily (or folio.sh does when Folio exits by itself). So a count of 2 means
# two attempts in a row never got that far: stop trying until the count is reset by hand
# (delete boot-count) or by a good run from the menu.
COUNT="$D/boot-count"
N=0
[ -f "$COUNT" ] && read -r N < "$COUNT"
case "$N" in
    '' | *[!0-9]*) N=0 ;;
esac
[ "${#N}" -gt 3 ] && N=999
[ "$N" -ge 2 ] && stock "boot-count is $N (two failed attempts)"
# If the count cannot be saved the guard cannot work, so do not start Folio.
{ echo $((N + 1)) > "$COUNT.tmp" && mv "$COUNT.tmp" "$COUNT"; } 2>/dev/null || stock "cannot write $COUNT"
sync

# 5. Start Folio in the background and let rcS carry on. rcS's environment (PLATFORM,
# LD_LIBRARY_PATH, DBUS_SESSION_BUS_ADDRESS, ...) is inherited. setsid detaches it from rcS's
# session; stdin/stdout/stderr go to /dev/null so nothing holds rcS's console or pipes.
#
# The subshell is a second safety net: if folio.sh ends WITHOUT having handed over to Kobo
# (killed, or failed before reaching nickel.sh, which creates the marker file), start Kobo
# right here, exactly like the lines in rcS that this gate replaced.
echo "boot-gate: launching folio.sh --boot, boot-count now $((N + 1)) ($(date))" >> "$LOG"
SETSID=
command -v setsid > /dev/null 2>&1 && SETSID=setsid
(
    $SETSID /bin/sh "$D/folio.sh" --boot
    if [ ! -e /tmp/folio-nickel-started ]; then
        echo "boot-gate: folio.sh ended without starting Kobo, starting it now ($(date))" >> "$LOG"
        /usr/local/Kobo/hindenburg &
        LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
    fi
) < /dev/null > /dev/null 2>&1 &
exit 0
