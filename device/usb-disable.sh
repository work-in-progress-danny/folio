#!/bin/sh
# Undo usb-enable.sh: remove the USB gadget, check the filesystem, remount /mnt/onboard.
#
# Run by Folio (from tmpfs). Idempotent. Logs every step to stderr. Exits non-zero only
# if the partition could not be mounted again.
#
# Facts: gadget teardown order from Plato's usb-disable.sh (mt8113t-ntx branch);
# partition and mount options from probe1.log; fsck as in Plato (dosfsck -a), minus the
# reboot-on-failure.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH
MNT=/mnt/onboard
G=/sys/kernel/config/usb_gadget/g1
SAVED_PART=/tmp/folio-usb-partition
OPTS=noatime,nodiratime,shortname=mixed,utf8,fmask=0022,dmask=0022,codepage=437,iocharset=iso8859-1,errors=remount-ro

log() { echo "usb-disable: $*" >&2; }

mounted_dev() {
    while read -r dev dir rest; do
        [ "$dir" = "$MNT" ] && echo "$dev"
    done < /proc/mounts | tail -n 1
}

is_mounted() { [ -n "$(mounted_dev)" ]; }

teardown() {
    [ -d "$G" ] || return 0
    log "tearing down gadget g1"
    [ -e "$G/UDC" ] && echo "" > "$G/UDC" 2>/dev/null
    [ -e "$G/functions/mass_storage.0/lun.0/file" ] && echo "" > "$G/functions/mass_storage.0/lun.0/file" 2>/dev/null
    rm -f "$G/configs/c.1/mass_storage.0"
    rmdir "$G/configs/c.1/strings/0x409" 2>/dev/null
    rmdir "$G/configs/c.1" 2>/dev/null
    rmdir "$G/functions/mass_storage.0" 2>/dev/null
    rmdir "$G/strings/0x409" 2>/dev/null
    rmdir "$G" 2>/dev/null
    if [ -d "$G" ]; then
        log "WARNING: $G could not be removed completely"
    fi
    sleep 1
    return 0
}

# Move what Folio logged to tmpfs onto the partition (Folio keeps appending to the file).
flush_log() {
    [ -n "$FOLIO_LOG_SRC" ] && [ -n "$FOLIO_LOG_DEST" ] && [ -s "$FOLIO_LOG_SRC" ] || return 0
    if cat "$FOLIO_LOG_SRC" >> "$FOLIO_LOG_DEST" 2>/dev/null; then
        : > "$FOLIO_LOG_SRC"
    fi
}

log "start"

if is_mounted && [ ! -d "$G" ]; then
    log "already disabled ($MNT is mounted, no gadget)"
    flush_log
    exit 0
fi

PART=$(mounted_dev)
if [ -z "$PART" ]; then
    if [ -s "$SAVED_PART" ]; then
        PART=$(cat "$SAVED_PART")
    else
        PART=/dev/mmcblk0p12
    fi
fi
log "partition $PART"

teardown

if is_mounted; then
    log "$MNT is mounted"
    flush_log
    exit 0
fi

echo 3 > /proc/sys/vm/drop_caches 2>/dev/null

for t in fsck.vfat dosfsck; do
    if command -v "$t" > /dev/null 2>&1; then
        log "$t -a $PART"
        "$t" -a "$PART" >&2
        log "$t exited with $?"
        break
    fi
done

i=0
while [ "$i" -lt 5 ]; do
    log "mount $PART on $MNT (try $((i + 1)))"
    if mount -t vfat -o "$OPTS" "$PART" "$MNT" >&2; then
        log "remounted $MNT"
        flush_log
        exit 0
    fi
    i=$((i + 1))
    sleep 1
done
log "CRITICAL: could not mount $PART on $MNT"
exit 1
