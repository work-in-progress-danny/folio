#!/bin/sh
# Remove the Folio boot takeover. Runs ON THE DEVICE as root, started by folio.sh when the flag
# file /mnt/onboard/.adds/folio/uninstall-boot exists, or by run-once-uninstall.sh from the root
# hook. Idempotent. Logs every step to stdout. Restores /etc/init.d/rcS and /etc/init.d/rcK from
# their stock copies (checked first), then removes boot-gate.sh and reset-guard.sh. Other files
# in /usr/local/folio (the root hook's hook.sh and hook-run.sh) are left alone; the folder goes
# only if it is then empty. Also handles the older gate-only install (rcK was never patched then).
# Non-zero exit means a stock file could not be restored (the patched rcS still fails open to
# Kobo's software, so the device still boots; use boot-backup/KoboRoot.tgz as the fallback).
#
# Same FOLIO_* path overrides as install-boot.sh, for tests/boot_patch_test.sh.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH

RCS=${FOLIO_RCS:-/etc/init.d/rcS}
RCS_STOCK=${FOLIO_RCS_STOCK:-/etc/init.d/rcS.stock}
RCK=${FOLIO_RCK:-/etc/init.d/rcK}
RCK_STOCK=${FOLIO_RCK_STOCK:-/etc/init.d/rcK.stock}
GATE_DIR=${FOLIO_GATE_DIR:-/usr/local/folio}
D=${FOLIO_DIR:-/mnt/onboard/.adds/folio}
BACKUP=$D/boot-backup
GATE_PATH=/usr/local/folio/boot-gate.sh
GUARD_PATH=/usr/local/folio/reset-guard.sh
# The line install-boot.sh puts at the end of rcK.
KL_NEW="grep -q ' /mnt/onboard ' /proc/mounts || dosfsck -a -w "'$(onboard_partition $PLATFORM)'

log() { echo "uninstall-boot: $*"; }
die() { log "ERROR: $*"; exit 1; }

md5_of() {
    if command -v md5sum > /dev/null 2>&1; then md5sum "$1" | cut -d' ' -f1; else md5 -q "$1"; fi
}

# Does file $1 carry any of our patches? $2 is rcS or rcK.
is_patched() {
    if [ "$2" = rcS ]; then
        grep -q -F "$GATE_PATH" "$1" || grep -q -F "$GUARD_PATH" "$1"
    else
        grep -q -x -F -- "$KL_NEW" "$1"
    fi
}

# Is $1 a stock $2 (rcS or rcK) we may restore? It must carry none of our patches, must pass
# sh -n, and must match the recorded md5 when the backup has one.
usable() {
    [ -s "$1" ] || return 1
    ! is_patched "$1" "$2" || { log "$1 carries our patch, not a stock $2"; return 1; }
    sh -n "$1" || { log "sh -n fails on $1"; return 1; }
    if [ -s "$BACKUP/$2.stock.md5" ]; then
        WANT=$(cut -d' ' -f1 "$BACKUP/$2.stock.md5")
        [ "$(md5_of "$1")" = "$WANT" ] || { log "$1 md5 does not match $BACKUP/$2.stock.md5"; return 1; }
        log "$1 matches the recorded md5 $WANT"
    else
        log "no recorded md5 to check $1 against"
    fi
}

# restore NAME TARGET STOCK: put the stock copy back if TARGET is patched.
restore() {
    NAME=$1; TARGET=$2; STOCK=$3
    if [ -f "$TARGET" ] && is_patched "$TARGET" "$NAME"; then
        log "$NAME is patched: restoring"
        if usable "$STOCK" "$NAME"; then
            SRC=$STOCK
        elif usable "$BACKUP/$NAME.stock" "$NAME"; then
            SRC=$BACKUP/$NAME.stock
        else
            die "no usable stock $NAME ($STOCK, $BACKUP/$NAME.stock); $NAME left as is"
        fi
        NEW=$TARGET.folio-new
        # cp -p so the restored file has the mode and owner of the stock copy.
        cp -p "$SRC" "$NEW" || die "cannot create $NEW"
        cmp "$SRC" "$NEW" > /dev/null 2>&1 || { rm -f "$NEW"; die "copy of $SRC differs"; }
        mv "$NEW" "$TARGET" || { rm -f "$NEW"; die "cannot move $NEW into place"; }
        sync
        log "restored $TARGET from $SRC"
    else
        log "$NAME does not carry our patch: nothing to restore"
    fi
}

main() {
    log "start $(date)"
    # Check both stock copies before touching either, so a bad rcK copy cannot leave rcS
    # restored and the scripts removed with rcK still patched.
    for PAIR in "rcS $RCS $RCS_STOCK" "rcK $RCK $RCK_STOCK"; do
        set -- $PAIR
        if [ -f "$2" ] && is_patched "$2" "$1"; then
            usable "$3" "$1" || usable "$BACKUP/$1.stock" "$1" || die "no usable stock $1 ($3, $BACKUP/$1.stock); nothing changed"
        fi
    done
    restore rcS "$RCS" "$RCS_STOCK"
    restore rcK "$RCK" "$RCK_STOCK"
    # Only our own files: the root hook keeps hook.sh and hook-run.sh in the same folder.
    for S in boot-gate.sh reset-guard.sh boot-gate.sh.new reset-guard.sh.new; do
        if [ -e "$GATE_DIR/$S" ]; then
            rm -f "$GATE_DIR/$S" || die "cannot remove $GATE_DIR/$S"
            log "removed $GATE_DIR/$S"
        fi
    done
    if [ -d "$GATE_DIR" ]; then
        if rmdir "$GATE_DIR" 2> /dev/null; then
            log "removed the empty folder $GATE_DIR"
        else
            log "$GATE_DIR still holds other files (the root hook?), kept"
        fi
        sync
    else
        log "$GATE_DIR is already gone"
    fi
    log "done"
}

main
