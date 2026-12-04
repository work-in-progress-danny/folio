#!/bin/sh
# Install the Folio boot gate. Runs ON THE DEVICE as root, started by folio.sh when the flag file
# /mnt/onboard/.adds/folio/install-boot exists. Logs every step to stdout. Exit 0 = installed (or
# already was); non-zero = failed, and /etc/init.d/rcS was NOT changed.
#
# What it does to the device (details in the step comments below):
#   - copies boot-gate.sh to /usr/local/folio/ (root filesystem)
#   - replaces the two rcS lines that start hindenburg and nickel with a gate that falls back to
#     starting them (see PATCH_BLOCK), leaving every other byte of rcS alone
#   - keeps the original rcS as /etc/init.d/rcS.stock and under boot-backup/ on the partition
#   - writes boot-backup/KoboRoot.tgz: copy it to /mnt/onboard/.kobo/KoboRoot.tgz and reboot to
#     restore the stock rcS through Kobo's own installer
#   - creates the boot-stock flag, so the next boot still goes to Kobo (the user deletes the flag
#     over USB to switch for real)
#
# Paths can be overridden with FOLIO_* environment variables so tests/boot_patch_test.sh can run
# the whole thing on a Mac against scratch directories.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH

RCS=${FOLIO_RCS:-/etc/init.d/rcS}
RCS_STOCK=${FOLIO_RCS_STOCK:-/etc/init.d/rcS.stock}
GATE_DIR=${FOLIO_GATE_DIR:-/usr/local/folio}
D=${FOLIO_DIR:-/mnt/onboard/.adds/folio}
SRC=${FOLIO_SRC:-$(dirname "$0")}
BACKUP=$D/boot-backup

# The two lines rcS uses to start Kobo's software. Matched as whole lines, each exactly once,
# and they must be adjacent (as in firmware 4.41.23145).
L1='/usr/local/Kobo/hindenburg &'
L2='LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &'
# Used by already_patched, and by the gate block below.
GATE_PATH=/usr/local/folio/boot-gate.sh

log() { echo "install-boot: $*"; }
die() { log "ERROR: $*"; exit 1; }

# Host (Mac) tests have no md5sum; the device (busybox) does.
md5_of() {
    if command -v md5sum > /dev/null 2>&1; then md5sum "$1" | cut -d' ' -f1; else md5 -q "$1"; fi
}

# "mode uid gid" of a file, to check the patched copy matches the original.
attrs_of() { ls -ln "$1" | awk '{print $1, $3, $4}'; }

# Writes the gate block (replacing L1 and L2) to stdout. Tabs are literal, as in rcS.
patch_block() {
    printf '%s\n' \
        "if [ -x $GATE_PATH ] && $GATE_PATH; then" \
        '	:' \
        'else' \
        "	$L1" \
        "	$L2" \
        'fi'
}

already_patched() { grep -q -F "$GATE_PATH" "$1"; }

# patch_rcs IN > OUT: copy IN, replacing L1 + L2 with the gate block. Returns non-zero (and the
# output must be discarded) unless L1 and L2 each occur exactly once, adjacent, L1 first.
patch_rcs() {
    IN=$1
    [ "$(grep -c -x -F -- "$L1" "$IN")" = 1 ] || { log "ERROR: line 1 to replace does not occur exactly once in $IN" >&2; return 1; }
    [ "$(grep -c -x -F -- "$L2" "$IN")" = 1 ] || { log "ERROR: line 2 to replace does not occur exactly once in $IN" >&2; return 1; }
    [ "$(tail -c 1 "$IN" | wc -l)" -eq 1 ] || { log "ERROR: $IN does not end with a newline" >&2; return 1; }
    PENDING=0
    # IFS= and -r so tabs, leading spaces and backslashes (rcS has \f and \0) pass through intact.
    while IFS= read -r LINE; do
        if [ "$PENDING" = 1 ]; then
            [ "$LINE" = "$L2" ] || { log "ERROR: line 2 does not directly follow line 1" >&2; return 1; }
            PENDING=0
        elif [ "$LINE" = "$L1" ]; then
            patch_block
            PENDING=1
        else
            printf '%s\n' "$LINE"
        fi
    done < "$IN"
    [ "$PENDING" = 0 ] || { log "ERROR: line 1 is the last line of $IN" >&2; return 1; }
}

# check_patch STOCK PATCHED: PATCHED must be STOCK with exactly L1+L2 replaced by the block.
# Rebuilt a second way (head / block / tail around the line number from grep -n) and compared
# byte for byte with cmp, so this does not trust the loop in patch_rcs.
check_patch() {
    K=$(grep -n -x -F -- "$L1" "$1" | cut -d: -f1)
    {
        head -n $((K - 1)) "$1"
        patch_block
        tail -n +$((K + 2)) "$1"
    } > "$2.expect" || return 1
    cmp "$2.expect" "$2" > /dev/null 2>&1 || { log "ERROR: patched file differs from the expected rebuild"; rm -f "$2.expect"; return 1; }
    rm -f "$2.expect"
    A=$(wc -l < "$1")
    B=$(wc -l < "$2")
    [ "$B" -eq $((A + 4)) ] || { log "ERROR: line count $A -> $B, expected +4"; return 1; }
    sh -n "$2" || { log "ERROR: sh -n fails on the patched file"; return 1; }
}

main() {
    log "start $(date)"
    log "PLATFORM=$PLATFORM PRODUCT=$PRODUCT"
    [ "$PLATFORM" = mt8113t-ntx ] || die "PLATFORM is not mt8113t-ntx, refusing"
    [ "$PRODUCT" = spaBW ] || die "PRODUCT is not spaBW, refusing"
    [ -f "$RCS" ] || die "$RCS not found"
    [ -s "$SRC/boot-gate.sh" ] || die "$SRC/boot-gate.sh missing"
    sh -n "$SRC/boot-gate.sh" || die "sh -n fails on $SRC/boot-gate.sh"
    log "rcS md5 $(md5_of "$RCS")"

    # Already installed: verify and stop. Nothing is changed.
    if already_patched "$RCS"; then
        log "rcS already calls $GATE_PATH: verifying"
        [ -x "$GATE_DIR/boot-gate.sh" ] || die "already patched, but $GATE_DIR/boot-gate.sh is missing or not executable"
        [ -s "$RCS_STOCK" ] || die "already patched, but $RCS_STOCK is missing"
        sh -n "$RCS" || die "already patched, but sh -n fails on $RCS"
        cmp "$SRC/boot-gate.sh" "$GATE_DIR/boot-gate.sh" > /dev/null 2>&1 || log "note: installed gate differs from $SRC/boot-gate.sh (uninstall, then install, to update)"
        log "already installed"
        return 0
    fi

    # --- Checks and the patched copy: nothing outside the temp file is touched yet. ---
    NEW=$RCS.folio-new
    trap 'rm -f "$NEW" "$NEW.expect"' EXIT
    # The existing stock copy, if any, must be this very rcS. (After a firmware update it may not
    # be; then a person has to decide, so stop.)
    if [ -e "$RCS_STOCK" ]; then
        cmp "$RCS" "$RCS_STOCK" > /dev/null 2>&1 || die "$RCS_STOCK exists and differs from the current rcS; not overwriting it, remove it by hand if it is stale"
        log "$RCS_STOCK already holds this rcS"
    fi
    if [ -e "$BACKUP/rcS.stock" ]; then
        cmp "$RCS" "$BACKUP/rcS.stock" > /dev/null 2>&1 || die "$BACKUP/rcS.stock exists and differs from the current rcS; not overwriting it"
    fi
    # cp -p first: the new file then has the owner and mode of the old one, and > keeps them.
    cp -p "$RCS" "$NEW" || die "cannot create $NEW"
    patch_rcs "$RCS" > "$NEW" || die "patching failed, rcS unchanged"
    check_patch "$RCS" "$NEW" || die "patched rcS failed verification, rcS unchanged"
    [ "$(attrs_of "$RCS")" = "$(attrs_of "$NEW")" ] || die "mode/owner of patched file differ: $(attrs_of "$RCS") vs $(attrs_of "$NEW")"
    log "patched copy verified (+4 lines, sh -n ok, mode/owner $(attrs_of "$NEW")); the change:"
    diff -u "$RCS" "$NEW"

    # --- Safety copies and the restore package, before rcS is touched. ---
    mkdir -p "$BACKUP" || die "cannot create $BACKUP"
    # Opt-out first, so the patched rcS never runs without it: the first reboot goes to Kobo.
    : > "$D/boot-stock" || die "cannot create $D/boot-stock"
    log "created $D/boot-stock (delete it over USB to make the device boot into Folio)"

    if [ ! -e "$RCS_STOCK" ]; then
        cp -p "$RCS" "$RCS_STOCK" || die "cannot create $RCS_STOCK"
        log "saved $RCS_STOCK"
    fi
    cmp "$RCS" "$RCS_STOCK" > /dev/null 2>&1 || die "$RCS_STOCK does not match rcS after copying"
    cp "$RCS" "$BACKUP/rcS.stock" 2> /dev/null || cmp "$RCS" "$BACKUP/rcS.stock" > /dev/null 2>&1 || die "cannot save $BACKUP/rcS.stock"
    echo "$(md5_of "$RCS")  rcS.stock" > "$BACKUP/rcS.stock.md5" || die "cannot write $BACKUP/rcS.stock.md5"
    log "saved $BACKUP/rcS.stock and rcS.stock.md5"

    # Restore package. Kobo's rcS runs `tar zxf /mnt/onboard/.kobo/KoboRoot.tgz -C /`, so member
    # names are relative to / ("./etc/init.d/rcS" or "etc/init.d/rcS" both land on /etc/init.d/rcS).
    STAGE=$BACKUP/stage.$$
    rm -rf "$STAGE"
    mkdir -p "$STAGE/etc/init.d" "$STAGE/check" || die "cannot create $STAGE"
    cp -p "$RCS_STOCK" "$STAGE/etc/init.d/rcS" || die "cannot stage rcS"
    tar czf "$STAGE/KoboRoot.tgz" -C "$STAGE" ./etc/init.d/rcS || die "cannot build KoboRoot.tgz"
    gunzip -t "$STAGE/KoboRoot.tgz" || die "KoboRoot.tgz fails gunzip -t"
    LISTING=$(tar tzf "$STAGE/KoboRoot.tgz")
    case "$LISTING" in
        ./etc/init.d/rcS | etc/init.d/rcS) ;;
        *) die "KoboRoot.tgz members are not exactly the one rcS: $LISTING" ;;
    esac
    tar tzvf "$STAGE/KoboRoot.tgz" | grep -q '^-rwxr-xr-x' || die "KoboRoot.tgz member is not mode 755: $(tar tzvf "$STAGE/KoboRoot.tgz")"
    tar zxf "$STAGE/KoboRoot.tgz" -C "$STAGE/check" || die "KoboRoot.tgz does not extract"
    cmp "$STAGE/check/etc/init.d/rcS" "$RCS_STOCK" > /dev/null 2>&1 || die "KoboRoot.tgz extracts to something other than the stock rcS"
    mv "$STAGE/KoboRoot.tgz" "$BACKUP/KoboRoot.tgz" || die "cannot place KoboRoot.tgz"
    rm -rf "$STAGE"
    log "built $BACKUP/KoboRoot.tgz (member: $LISTING, mode 755, extracts to stock rcS)"

    # --- The change: gate first, then the rcS that calls it. ---
    mkdir -p "$GATE_DIR" || die "cannot create $GATE_DIR"
    chmod 755 "$GATE_DIR"
    cp "$SRC/boot-gate.sh" "$GATE_DIR/boot-gate.sh.new" || die "cannot copy the gate"
    chmod 755 "$GATE_DIR/boot-gate.sh.new"
    mv "$GATE_DIR/boot-gate.sh.new" "$GATE_DIR/boot-gate.sh" || die "cannot place the gate"
    cmp "$SRC/boot-gate.sh" "$GATE_DIR/boot-gate.sh" > /dev/null 2>&1 || die "installed gate differs from source"
    sync
    log "installed $GATE_DIR/boot-gate.sh"

    mv "$NEW" "$RCS" || die "cannot move the patched rcS into place"
    sync
    log "installed patched $RCS"
    cmp "$RCS_STOCK" "$BACKUP/rcS.stock" > /dev/null 2>&1 || log "warning: rcS.stock copies differ"
    log "done. To undo: create $D/uninstall-boot and launch Folio, or copy $BACKUP/KoboRoot.tgz to /mnt/onboard/.kobo/KoboRoot.tgz and reboot."
}

main
