#!/bin/sh
# Export the Kobo user partition (/mnt/onboard) to a USB host as mass storage.
#
# Run by Folio (from tmpfs, because it unmounts the partition Folio is installed on).
# Idempotent. Logs every step to stderr. On ANY failure it tears the gadget down and
# remounts /mnt/onboard, then exits non-zero: it never leaves the partition unmounted.
#
# Facts (see the notes in the commit / report):
#   - configfs gadget "g1" with a mass_storage function on the MTK platform, UDC
#     11211000.usb, vendor 0x2237, product 0x4239 (Clara BW): Plato's usb-enable.sh and
#     plato.sh (mt8113t-ntx branch, model 391).
#   - partition /dev/mmcblk0p12 and the vfat mount options: probe1.log (mounts).
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH
MNT=/mnt/onboard
G=/sys/kernel/config/usb_gadget/g1
CONFIGFS=/sys/kernel/config
SAVED_PART=/tmp/folio-usb-partition
VENDOR_ID=0x2237
OPTS=noatime,nodiratime,shortname=mixed,utf8,fmask=0022,dmask=0022,codepage=437,iocharset=iso8859-1,errors=remount-ro

log() { echo "usb-enable: $*" >&2; }

PLATFORM=${PLATFORM:-mt8113t-ntx}
if [ "$PLATFORM" != mt8113t-ntx ]; then
    log "unsupported platform '$PLATFORM' (only mt8113t-ntx)"
    exit 2
fi

# Echo the device mounted on $MNT, if any.
mounted_dev() {
    while read -r dev dir rest; do
        [ "$dir" = "$MNT" ] && echo "$dev"
    done < /proc/mounts | tail -n 1
}

is_mounted() { [ -n "$(mounted_dev)" ]; }

gadget_bound() { [ -n "$(cat "$G/UDC" 2>/dev/null)" ]; }

# Log every process that keeps $MNT busy (open files, cwd, exe, mappings).
holders() {
    for p in /proc/[0-9]*; do
        pid=${p#/proc/}
        for f in "$p"/fd/* "$p"/cwd "$p"/exe "$p"/root; do
            t=$(readlink "$f" 2>/dev/null) || continue
            case "$t" in
                "$MNT"|"$MNT"/*) log "busy: pid $pid ($(cat "$p/comm" 2>/dev/null)) holds $t"; break ;;
            esac
        done
        if grep -q " $MNT/" "$p/maps" 2>/dev/null; then
            log "busy: pid $pid ($(cat "$p/comm" 2>/dev/null)) maps a file under $MNT"
        fi
    done
}

# Unbind and remove our gadget. Every step may fail harmlessly.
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
    sleep 1
    return 0
}

# fsck (if the tool exists) and mount the partition again, retrying a few times.
remount() {
    is_mounted && return 0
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
            return 0
        fi
        i=$((i + 1))
        sleep 1
    done
    return 1
}

die() {
    log "FAILED: $*"
    teardown
    if ! remount; then
        log "CRITICAL: $MNT is NOT mounted and could not be remounted"
    fi
    exit 1
}

# Unbind any other gadget that holds the UDC (e.g. one left by Nickel).
free_udc() {
    for d in "$CONFIGFS"/usb_gadget/*; do
        [ -d "$d" ] || continue
        [ "$d" = "$G" ] && continue
        if [ -n "$(cat "$d/UDC" 2>/dev/null)" ]; then
            log "unbinding foreign gadget $d ($(cat "$d/UDC"))"
            echo "" > "$d/UDC" 2>/dev/null
        fi
    done
}

log "start"

# Partition: from the live mount, else what an earlier run saved, else the known one.
PART=$(mounted_dev)
if [ -n "$PART" ]; then
    echo "$PART" > "$SAVED_PART"
elif [ -s "$SAVED_PART" ]; then
    PART=$(cat "$SAVED_PART")
else
    PART=/dev/mmcblk0p12
fi
log "partition $PART"

# Idempotent: already exported.
if ! is_mounted && gadget_bound; then
    log "already exported"
    exit 0
fi

[ -b "$PART" ] || die "$PART is not a block device"

# configfs / gadget modules (GUESS: only needed if the kernel does not have them built in).
if [ ! -d "$CONFIGFS/usb_gadget" ]; then
    log "no usb_gadget in configfs, trying to load it"
    mountpoint -q "$CONFIGFS" 2>/dev/null || mount -t configfs none "$CONFIGFS" >&2
    for m in configfs libcomposite usb_f_mass_storage; do
        f=/drivers/$PLATFORM/usb/gadget/$m.ko
        [ -e "$f" ] && insmod "$f" >&2
    done
    [ -d "$CONFIGFS/usb_gadget" ] || die "no usb_gadget support in configfs"
fi

# Identity strings, read while the partition is still mounted (plato.sh).
SERIAL_NUMBER=${SERIAL_NUMBER:-}
FIRMWARE_VERSION=${FIRMWARE_VERSION:-}
if is_mounted && [ -r "$MNT/.kobo/version" ]; then
    line=$(cat "$MNT/.kobo/version")
    [ -n "$SERIAL_NUMBER" ] || SERIAL_NUMBER=$(echo "$line" | cut -f 1 -d ',')
    [ -n "$FIRMWARE_VERSION" ] || FIRMWARE_VERSION=$(echo "$line" | cut -f 3 -d ',')
fi
PRODUCT_ID=${PRODUCT_ID:-0x4239}
SERIAL_NUMBER=${SERIAL_NUMBER:-N666999666999}
FIRMWARE_VERSION=${FIRMWARE_VERSION:-9.8.76543}
log "ids: vendor $VENDOR_ID product $PRODUCT_ID serial $SERIAL_NUMBER firmware $FIRMWARE_VERSION"

# A leftover gadget from an earlier run.
if [ -d "$G" ]; then
    log "stale gadget g1 found"
    teardown
fi

if is_mounted; then
    # Put the session log on the partition before it is exported, so the host can read
    # the current session (it lives in tmpfs while Folio runs).
    if [ -n "$FOLIO_LOG_SRC" ] && [ -n "$FOLIO_LOG_DEST" ] && [ -s "$FOLIO_LOG_SRC" ]; then
        cat "$FOLIO_LOG_SRC" >> "$FOLIO_LOG_DEST" 2>/dev/null && : > "$FOLIO_LOG_SRC"
    fi
    log "sync"
    sync
    i=0
    while is_mounted; do
        log "umount $MNT (try $((i + 1)))"
        umount "$MNT" >&2 && break
        i=$((i + 1))
        if [ "$i" -ge 3 ]; then
            holders
            # Never a lazy unmount: with files still open the host and we would both write.
            die "cannot unmount $MNT"
        fi
        sleep 1
    done
fi
log "unmounted"
sync
echo 3 > /proc/sys/vm/drop_caches 2>/dev/null

UDC=$(ls /sys/class/udc 2>/dev/null | head -n 1)
[ -n "$UDC" ] || UDC=11211000.usb
log "UDC $UDC"

mkdir -p "$G/strings/0x409" || die "mkdir gadget"
echo "$VENDOR_ID" > "$G/idVendor" || die "idVendor"
echo "$PRODUCT_ID" > "$G/idProduct" || die "idProduct"
echo "$SERIAL_NUMBER" > "$G/strings/0x409/serialnumber" || die "serialnumber"
echo Kobo > "$G/strings/0x409/manufacturer" || die "manufacturer"
echo "eReader-$FIRMWARE_VERSION" > "$G/strings/0x409/product" || die "product"
mkdir -p "$G/configs/c.1/strings/0x409" || die "mkdir config"
echo KOBOeReader > "$G/configs/c.1/strings/0x409/configuration" || die "configuration"
mkdir -p "$G/functions/mass_storage.0/lun.0" || die "mkdir mass_storage function"
# GUESS: lets the host eject the medium (we then see an empty lun.0/file).
[ -e "$G/functions/mass_storage.0/lun.0/removable" ] && echo 1 > "$G/functions/mass_storage.0/lun.0/removable" 2>/dev/null
echo "$PART" > "$G/functions/mass_storage.0/lun.0/file" || die "cannot set lun.0/file to $PART"
ln -s "$G/functions/mass_storage.0" "$G/configs/c.1" || die "link function into config"
log "gadget configured, binding $UDC"
# The controller can still be busy for a moment right after the cable goes in (seen on the
# Clara BW: "Device or resource busy" 0 s after plug-in, fine on the next plug-in), so retry.
TRY=1
until echo "$UDC" > "$G/UDC" 2>/dev/null; do
    [ "$TRY" -ge 6 ] && die "cannot bind $UDC after $TRY tries"
    log "bind failed (try $TRY), freeing the UDC and retrying"
    free_udc
    sleep 1
    TRY=$((TRY + 1))
done
gadget_bound || die "UDC did not bind"
log "exported $PART as USB mass storage"
exit 0
