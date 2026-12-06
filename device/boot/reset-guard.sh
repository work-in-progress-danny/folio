#!/bin/sh
# Reset guard: installed as /usr/local/folio/reset-guard.sh (root filesystem) and called from the
# patched rcS in place of the condition that decides whether to offer Kobo's factory reset:
#
#   if /usr/local/folio/reset-guard.sh $? $FS_CORRUPT $FORCE_FACTORY_RESET $ONBOARD_PARTITION; then
#
# where $? is the status of `pickel should-factory-reset`. Kobo's rcS offers the reset when that
# status is not 0, when the four dosfsck runs all failed (FS_CORRUPT=1), or when pickel is missing
# (FORCE_FACTORY_RESET=1). The check can fail on a healthy partition, e.g. after an unclean
# shutdown, so this decides whether the storage is really unusable.
#
# Exit 0 = "show Kobo's reset prompt". ANY other status = "carry on booting". So a missing,
# unreadable or broken guard (sh prints an error, the `if` is false) never resets the device.
# Every doubt exits 1.
#
# Flags all clear: exit 1, silently. Otherwise try to mount the partition read-only (up to 3
# times, 1 s apart) and unmount it again: if that works the storage is usable, so exit 1 and
# let rcS go on; if all 3 fail, exit 0 (the prompt needs a deliberate tap). Nothing is ever
# written to the partition. The decision is logged to tmpfs; boot-gate.sh copies the log to
# .adds/folio/reset-guard.txt once the storage is mounted.
#
# FOLIO_* variables override the paths and commands, for tests/boot_patch_test.sh.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH

MNT=${FOLIO_ONBOARD:-/mnt/onboard}
LOG=${FOLIO_GUARD_LOG:-/tmp/folio-reset-guard.log}
PROC_MOUNTS=${FOLIO_PROC_MOUNTS:-/proc/mounts}
MOUNT=${FOLIO_MOUNT:-mount}
UMOUNT=${FOLIO_UMOUNT:-umount}
SLEEP=${FOLIO_SLEEP:-sleep}

# Four arguments: pickel status (a number), FS_CORRUPT and FORCE_FACTORY_RESET (0 or 1), and the
# partition device. Anything else is a bug somewhere: do not offer a reset.
[ "$#" -eq 4 ] || exit 1
case $1 in '' | *[!0-9]*) exit 1 ;; esac
case $2 in 0 | 1) ;; *) exit 1 ;; esac
case $3 in 0 | 1) ;; *) exit 1 ;; esac
case $4 in /*) ;; *) exit 1 ;; esac

# All clear: Kobo's own condition is false, nothing to decide.
[ "$1" = 0 ] && [ "$2" = 0 ] && [ "$3" = 0 ] && exit 1

note() { echo "reset-guard: pickel=$1 fs_corrupt=$2 force=$3 $4 ($(date))" >> "$LOG" 2> /dev/null; }

# Already mounted: someone else has the partition, so it is usable. Do not touch it.
if grep -q " $MNT " "$PROC_MOUNTS" 2> /dev/null; then
    note "$1" "$2" "$3" "$MNT already mounted -> no reset prompt"
    exit 1
fi

TRY=1
while [ "$TRY" -le 3 ]; do
    if "$MOUNT" -t vfat -o ro "$4" "$MNT" > /dev/null 2>&1; then
        "$UMOUNT" "$MNT" > /dev/null 2>&1 || "$UMOUNT" -l "$MNT" > /dev/null 2>&1
        note "$1" "$2" "$3" "$4 mounts read-only on try $TRY -> no reset prompt"
        exit 1
    fi
    [ "$TRY" -lt 3 ] && "$SLEEP" 1
    TRY=$((TRY + 1))
done
note "$1" "$2" "$3" "$4 failed 3 read-only mounts -> reset prompt"
exit 0
