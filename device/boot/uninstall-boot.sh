#!/bin/sh
# Remove the Folio boot gate. Runs ON THE DEVICE as root, started by folio.sh when the flag file
# /mnt/onboard/.adds/folio/uninstall-boot exists. Idempotent. Logs every step to stdout.
# Non-zero exit means the stock rcS could not be restored (the patched one still fails open to
# Kobo's software, so the device still boots; use boot-backup/KoboRoot.tgz as the fallback).
#
# Same FOLIO_* path overrides as install-boot.sh, for tests/boot_patch_test.sh.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH

RCS=${FOLIO_RCS:-/etc/init.d/rcS}
RCS_STOCK=${FOLIO_RCS_STOCK:-/etc/init.d/rcS.stock}
GATE_DIR=${FOLIO_GATE_DIR:-/usr/local/folio}
D=${FOLIO_DIR:-/mnt/onboard/.adds/folio}
BACKUP=$D/boot-backup
GATE_PATH=/usr/local/folio/boot-gate.sh

log() { echo "uninstall-boot: $*"; }
die() { log "ERROR: $*"; exit 1; }

md5_of() {
    if command -v md5sum > /dev/null 2>&1; then md5sum "$1" | cut -d' ' -f1; else md5 -q "$1"; fi
}

# Is $1 a stock rcS we may restore? It must not call the gate, must pass sh -n, and must match
# the recorded md5 when the backup has one.
usable() {
    [ -s "$1" ] || return 1
    ! grep -q -F "$GATE_PATH" "$1" || { log "$1 calls the gate, not a stock rcS"; return 1; }
    sh -n "$1" || { log "sh -n fails on $1"; return 1; }
    if [ -s "$BACKUP/rcS.stock.md5" ]; then
        WANT=$(cut -d' ' -f1 "$BACKUP/rcS.stock.md5")
        [ "$(md5_of "$1")" = "$WANT" ] || { log "$1 md5 does not match $BACKUP/rcS.stock.md5"; return 1; }
        log "$1 matches the recorded md5 $WANT"
    else
        log "no recorded md5 to check $1 against"
    fi
}

main() {
    log "start $(date)"
    if [ -f "$RCS" ] && grep -q -F "$GATE_PATH" "$RCS"; then
        log "rcS is patched: restoring"
        if usable "$RCS_STOCK"; then
            SRC=$RCS_STOCK
        elif usable "$BACKUP/rcS.stock"; then
            SRC=$BACKUP/rcS.stock
        else
            die "no usable stock rcS ($RCS_STOCK, $BACKUP/rcS.stock); rcS left as is"
        fi
        NEW=$RCS.folio-new
        # cp -p so the restored file has the mode and owner of the stock copy.
        cp -p "$SRC" "$NEW" || die "cannot create $NEW"
        cmp "$SRC" "$NEW" > /dev/null 2>&1 || { rm -f "$NEW"; die "copy of $SRC differs"; }
        mv "$NEW" "$RCS" || { rm -f "$NEW"; die "cannot move $NEW into place"; }
        sync
        log "restored $RCS from $SRC"
    else
        log "rcS does not call the gate: nothing to restore"
    fi
    if [ -d "$GATE_DIR" ]; then
        rm -rf "$GATE_DIR" || die "cannot remove $GATE_DIR"
        sync
        log "removed $GATE_DIR"
    else
        log "$GATE_DIR is already gone"
    fi
    log "done"
}

main
