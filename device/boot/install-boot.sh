#!/bin/sh
# Install the Folio boot takeover (stage 1). Runs ON THE DEVICE as root, started by folio.sh when
# the flag file /mnt/onboard/.adds/folio/install-boot exists, or by run-once-install.sh from the
# root hook. Logs every step to stdout. Exit 0 = installed (or already was); non-zero = failed,
# and /etc/init.d/rcS and /etc/init.d/rcK were NOT changed.
#
# What it does to the device (details in the step comments below):
#   - rcS patch 1 (the gate): the two lines that start hindenburg and nickel become a call to
#     boot-gate.sh that falls back to starting them (see patch_block)
#   - rcS patch 2 (the reset guard): the `if` that decides whether to show Kobo's factory-reset
#     prompt calls reset-guard.sh, which only lets the prompt through when the storage cannot
#     be mounted (see GL_NEW)
#   - rcK patch: the shutdown script's final `dosfsck -a -w` (a repairing check) is skipped while
#     /mnt/onboard is still mounted (see KL_NEW)
#   - every other byte of rcS and rcK is left alone
#   - copies boot-gate.sh and reset-guard.sh to /usr/local/folio/ (root filesystem)
#   - keeps the originals as /etc/init.d/rcS.stock, rcK.stock and under boot-backup/
#   - writes boot-backup/KoboRoot.tgz (stock rcS and rcK, nothing else): copy it to
#     /mnt/onboard/.kobo/KoboRoot.tgz and reboot to restore both through Kobo's own installer
#   - creates the boot-stock flag, so the next boot still goes to Kobo (the user deletes the flag
#     over USB to switch for real)
#
# All checks run and all patched copies are built and verified before anything on the device
# changes. An older gate-only install (rcS has the gate but not the guard) is refused: uninstall
# first.
#
# Paths can be overridden with FOLIO_* environment variables so tests/boot_patch_test.sh can run
# the whole thing on a Mac against scratch directories.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH

RCS=${FOLIO_RCS:-/etc/init.d/rcS}
RCS_STOCK=${FOLIO_RCS_STOCK:-/etc/init.d/rcS.stock}
RCK=${FOLIO_RCK:-/etc/init.d/rcK}
RCK_STOCK=${FOLIO_RCK_STOCK:-/etc/init.d/rcK.stock}
GATE_DIR=${FOLIO_GATE_DIR:-/usr/local/folio}
D=${FOLIO_DIR:-/mnt/onboard/.adds/folio}
SRC=${FOLIO_SRC:-$(dirname "$0")}
KOBO_CONFIG=${FOLIO_KOBO_CONFIG:-/bin/kobo_config.sh}
HWCONFIG=${FOLIO_NTX_HWCONFIG:-ntx_hwconfig}
HWCONFIG_PART=${FOLIO_HWCONFIG_PART:-/dev/mmcblk0p6}
BACKUP=$D/boot-backup

# The two lines rcS uses to start Kobo's software. Matched as whole lines, each exactly once,
# and they must be adjacent (as in firmware 4.41.23145 and 4.46).
L1='/usr/local/Kobo/hindenburg &'
L2='LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &'
# Used by the "already installed" detection, and by the blocks below.
GATE_PATH=/usr/local/folio/boot-gate.sh
GUARD_PATH=/usr/local/folio/reset-guard.sh
# rcS's factory-reset condition, matched as a whole line exactly once (same text in 4.41 and
# 4.46), and what replaces it. $? is pickel's status; the guard exits 0 to show the prompt.
GL_OLD='if [ $? != 0 ] || [ $FS_CORRUPT == 1 ] || [ $FORCE_FACTORY_RESET == 1 ]; then'
GL_NEW="if $GUARD_PATH"' $? $FS_CORRUPT $FORCE_FACTORY_RESET $ONBOARD_PARTITION; then'
# rcK's last line (4.46), matched as a whole line exactly once, and what replaces it.
KL_OLD='dosfsck -a -w $(onboard_partition $PLATFORM)'
KL_NEW="grep -q ' /mnt/onboard ' /proc/mounts || $KL_OLD"

log() { echo "install-boot: $*"; }
die() { log "ERROR: $*"; exit 1; }

# Host (Mac) tests have no md5sum; the device (busybox) does.
md5_of() {
    if command -v md5sum > /dev/null 2>&1; then md5sum "$1" | cut -d' ' -f1; else md5 -q "$1"; fi
}

# "mode uid gid" of a file, to check the patched copy matches the original.
attrs_of() { ls -ln "$1" | awk '{print $1, $3, $4}'; }

# First line of a command's output without blanks or CRs ("" if it fails).
first_word() { "$@" 2> /dev/null | head -n 1 | tr -d ' \r\t'; }

# Fill in PLATFORM and PRODUCT the way rcS does when the environment does not have them (the
# root hook starts jobs with an almost empty one). rcS: PLATFORM=$CPU-ntx with CPU from
# ntx_hwconfig; PRODUCT=$PRODUCT_BASE_NAME$ODM, the two outputs of kobo_config.sh (4.46 appends
# the ODM name, which is empty for most boards, "TPV" for PCB E60V0*; 4.41 had no suffix).
derive_env() {
    if [ -z "$PLATFORM" ]; then
        CPU=$(first_word "$HWCONFIG" -S 1 -p "$HWCONFIG_PART" CPU)
        [ -n "$CPU" ] && PLATFORM=$CPU-ntx
        log "PLATFORM was unset, derived from ntx_hwconfig: ${PLATFORM:-nothing}"
    fi
    BASE=
    ODM=
    if [ -x "$KOBO_CONFIG" ]; then
        BASE=$(first_word "$KOBO_CONFIG")
        ODM=$(first_word "$KOBO_CONFIG" --odm)
    fi
    if [ -z "$PRODUCT" ]; then
        PRODUCT=$BASE$ODM
        log "PRODUCT was unset, derived from $KOBO_CONFIG: ${PRODUCT:-nothing} (base '$BASE', ODM '$ODM')"
    fi
}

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

# patch_line IN OLD NEW LASTONLY > OUT: copy IN, replacing the one line OLD with NEW. Returns
# non-zero (output to be discarded) unless OLD occurs exactly once as a whole line (and, with
# LASTONLY=1, is the last line).
patch_line() {
    IN=$1
    [ "$(grep -c -x -F -- "$2" "$IN")" = 1 ] || { log "ERROR: line to replace does not occur exactly once in $IN: $2" >&2; return 1; }
    [ "$(tail -c 1 "$IN" | wc -l)" -eq 1 ] || { log "ERROR: $IN does not end with a newline" >&2; return 1; }
    if [ "$4" = 1 ]; then
        [ "$(tail -n 1 "$IN")" = "$2" ] || { log "ERROR: line to replace is not the last line of $IN" >&2; return 1; }
    fi
    while IFS= read -r LINE; do
        if [ "$LINE" = "$2" ]; then printf '%s\n' "$3"; else printf '%s\n' "$LINE"; fi
    done < "$IN"
}

# check_line_patch IN OUT OLD NEW: OUT must be IN with exactly the line OLD replaced by NEW,
# rebuilt a second way (head / NEW / tail) and compared with cmp; same line count; sh -n.
check_line_patch() {
    K=$(grep -n -x -F -- "$3" "$1" | cut -d: -f1)
    {
        head -n $((K - 1)) "$1"
        printf '%s\n' "$4"
        tail -n +$((K + 1)) "$1"
    } > "$2.expect" || return 1
    cmp "$2.expect" "$2" > /dev/null 2>&1 || { log "ERROR: patched $2 differs from the expected rebuild"; rm -f "$2.expect"; return 1; }
    rm -f "$2.expect"
    [ "$(wc -l < "$1")" -eq "$(wc -l < "$2")" ] || { log "ERROR: line count of $2 changed"; return 1; }
    sh -n "$2" || { log "ERROR: sh -n fails on $2"; return 1; }
}

# install_script NAME: copy $SRC/NAME to $GATE_DIR/NAME (mode 755) through a temp name.
install_script() {
    cp "$SRC/$1" "$GATE_DIR/$1.new" || die "cannot copy $1"
    chmod 755 "$GATE_DIR/$1.new"
    mv "$GATE_DIR/$1.new" "$GATE_DIR/$1" || die "cannot place $1"
    cmp "$SRC/$1" "$GATE_DIR/$1" > /dev/null 2>&1 || die "installed $1 differs from source"
    log "installed $GATE_DIR/$1"
}

main() {
    log "start $(date)"
    derive_env
    log "PLATFORM=$PLATFORM PRODUCT=$PRODUCT"
    [ "$PLATFORM" = mt8113t-ntx ] || die "PLATFORM is not mt8113t-ntx, refusing"
    # spaBW; 4.46 appends the ODM name (empty on some boards) to PRODUCT, so accept that too.
    case $PRODUCT in
        spaBW) ;;
        spaBW?*) [ -n "$ODM" ] && [ "$PRODUCT" = "spaBW$ODM" ] || die "PRODUCT is not spaBW (or spaBW plus this board's ODM name), refusing" ;;
        *) die "PRODUCT is not spaBW, refusing" ;;
    esac
    [ -z "$BASE" ] || [ "$BASE" = spaBW ] || die "kobo_config.sh says $BASE, not spaBW, refusing"
    [ -f "$RCS" ] || die "$RCS not found"
    [ -f "$RCK" ] || die "$RCK not found (this installer patches both rcS and rcK)"
    for S in boot-gate.sh reset-guard.sh; do
        [ -s "$SRC/$S" ] || die "$SRC/$S missing"
        sh -n "$SRC/$S" || die "sh -n fails on $SRC/$S"
    done
    log "rcS md5 $(md5_of "$RCS")"
    log "rcK md5 $(md5_of "$RCK")"

    HAS_GATE=0; HAS_GUARD=0; HAS_RCK=0
    grep -q -F "$GATE_PATH" "$RCS" && HAS_GATE=1
    grep -q -F "$GUARD_PATH" "$RCS" && HAS_GUARD=1
    grep -q -x -F -- "$KL_NEW" "$RCK" && HAS_RCK=1

    case "$HAS_GATE$HAS_GUARD$HAS_RCK" in
        111)
            # Fully installed: verify and stop. Nothing is changed.
            log "rcS and rcK are already patched: verifying"
            [ "$(grep -c -x -F -- "$GL_NEW" "$RCS")" = 1 ] || die "already patched, but the reset guard line is not in $RCS exactly once"
            for S in boot-gate.sh reset-guard.sh; do
                [ -x "$GATE_DIR/$S" ] || die "already patched, but $GATE_DIR/$S is missing or not executable"
                cmp "$SRC/$S" "$GATE_DIR/$S" > /dev/null 2>&1 || log "note: installed $S differs from $SRC/$S (uninstall, then install, to update)"
            done
            [ -s "$RCS_STOCK" ] || die "already patched, but $RCS_STOCK is missing"
            [ -s "$RCK_STOCK" ] || die "already patched, but $RCK_STOCK is missing"
            sh -n "$RCS" || die "already patched, but sh -n fails on $RCS"
            sh -n "$RCK" || die "already patched, but sh -n fails on $RCK"
            log "already installed"
            return 0
            ;;
        000) ;;
        100)
            die "an older install is present (rcS has the boot gate but no reset guard, rcK is not patched). Not upgrading in place: uninstall first (create $D/uninstall-boot and launch Folio, or run uninstall-boot.sh), then install again"
            ;;
        *)
            die "rcS/rcK are partly patched (gate $HAS_GATE, reset guard $HAS_GUARD, rcK $HAS_RCK). Uninstall first (create $D/uninstall-boot and launch Folio, or run uninstall-boot.sh); if that fails, restore from $BACKUP/KoboRoot.tgz"
            ;;
    esac

    # --- Checks and the patched copies: nothing outside the temp files is touched yet. ---
    NEW=$RCS.folio-new
    NEW1=$RCS.folio-gate
    NEWK=$RCK.folio-new
    trap 'rm -f "$NEW" "$NEW.expect" "$NEW1" "$NEW1.expect" "$NEWK" "$NEWK.expect"' EXIT
    # An existing stock copy must be this very file. (After a firmware update it may not be;
    # then a person has to decide, so stop.)
    if [ -e "$RCS_STOCK" ]; then
        cmp "$RCS" "$RCS_STOCK" > /dev/null 2>&1 || die "$RCS_STOCK exists and differs from the current rcS; not overwriting it, remove it by hand if it is stale"
        log "$RCS_STOCK already holds this rcS"
    fi
    if [ -e "$BACKUP/rcS.stock" ]; then
        cmp "$RCS" "$BACKUP/rcS.stock" > /dev/null 2>&1 || die "$BACKUP/rcS.stock exists and differs from the current rcS; not overwriting it"
    fi
    if [ -e "$RCK_STOCK" ]; then
        cmp "$RCK" "$RCK_STOCK" > /dev/null 2>&1 || die "$RCK_STOCK exists and differs from the current rcK; not overwriting it, remove it by hand if it is stale"
        log "$RCK_STOCK already holds this rcK"
    fi
    if [ -e "$BACKUP/rcK.stock" ]; then
        cmp "$RCK" "$BACKUP/rcK.stock" > /dev/null 2>&1 || die "$BACKUP/rcK.stock exists and differs from the current rcK; not overwriting it"
    fi
    # The lines to patch must be there exactly once (checked first, so the error names the line).
    [ "$(grep -c -x -F -- "$GL_OLD" "$RCS")" = 1 ] || die "the factory-reset condition does not occur exactly once in $RCS, nothing changed"
    [ "$(grep -c -x -F -- "$KL_OLD" "$RCK")" = 1 ] || die "the last rcK line does not occur exactly once in $RCK, nothing changed"
    # cp -p first: the new file then has the owner and mode of the old one, and > keeps them.
    cp -p "$RCS" "$NEW1" || die "cannot create $NEW1"
    cp -p "$RCS" "$NEW" || die "cannot create $NEW"
    cp -p "$RCK" "$NEWK" || die "cannot create $NEWK"
    # rcS: patch 1 (gate) on the stock file, then patch 2 (reset guard) on that result.
    patch_rcs "$RCS" > "$NEW1" || die "gate patch failed, nothing changed"
    check_patch "$RCS" "$NEW1" || die "gate-patched rcS failed verification, nothing changed"
    patch_line "$NEW1" "$GL_OLD" "$GL_NEW" 0 > "$NEW" || die "reset guard patch failed, nothing changed"
    check_line_patch "$NEW1" "$NEW" "$GL_OLD" "$GL_NEW" || die "reset-guard-patched rcS failed verification, nothing changed"
    [ "$(wc -l < "$NEW")" -eq $(($(wc -l < "$RCS") + 4)) ] || die "patched rcS is not stock +4 lines"
    [ "$(attrs_of "$RCS")" = "$(attrs_of "$NEW")" ] || die "mode/owner of patched rcS differ: $(attrs_of "$RCS") vs $(attrs_of "$NEW")"
    rm -f "$NEW1"
    # rcK: the final line.
    patch_line "$RCK" "$KL_OLD" "$KL_NEW" 1 > "$NEWK" || die "rcK patch failed, nothing changed"
    check_line_patch "$RCK" "$NEWK" "$KL_OLD" "$KL_NEW" || die "patched rcK failed verification, nothing changed"
    [ "$(attrs_of "$RCK")" = "$(attrs_of "$NEWK")" ] || die "mode/owner of patched rcK differ: $(attrs_of "$RCK") vs $(attrs_of "$NEWK")"
    log "patched rcS verified (+4 lines, sh -n ok, mode/owner $(attrs_of "$NEW")); the change:"
    diff -u "$RCS" "$NEW"
    log "patched rcK verified (same line count, sh -n ok, mode/owner $(attrs_of "$NEWK")); the change:"
    diff -u "$RCK" "$NEWK"

    # --- Safety copies and the restore package, before anything is touched. ---
    mkdir -p "$BACKUP" || die "cannot create $BACKUP"
    # Opt-out first, so the patched rcS never runs without it: the first reboot goes to Kobo.
    : > "$D/boot-stock" || die "cannot create $D/boot-stock"
    log "created $D/boot-stock (delete it over USB to make the device boot into Folio)"

    if [ ! -e "$RCS_STOCK" ]; then
        cp -p "$RCS" "$RCS_STOCK" || die "cannot create $RCS_STOCK"
        log "saved $RCS_STOCK"
    fi
    cmp "$RCS" "$RCS_STOCK" > /dev/null 2>&1 || die "$RCS_STOCK does not match rcS after copying"
    if [ ! -e "$RCK_STOCK" ]; then
        cp -p "$RCK" "$RCK_STOCK" || die "cannot create $RCK_STOCK"
        log "saved $RCK_STOCK"
    fi
    cmp "$RCK" "$RCK_STOCK" > /dev/null 2>&1 || die "$RCK_STOCK does not match rcK after copying"
    cp "$RCS" "$BACKUP/rcS.stock" 2> /dev/null || cmp "$RCS" "$BACKUP/rcS.stock" > /dev/null 2>&1 || die "cannot save $BACKUP/rcS.stock"
    echo "$(md5_of "$RCS")  rcS.stock" > "$BACKUP/rcS.stock.md5" || die "cannot write $BACKUP/rcS.stock.md5"
    cp "$RCK" "$BACKUP/rcK.stock" 2> /dev/null || cmp "$RCK" "$BACKUP/rcK.stock" > /dev/null 2>&1 || die "cannot save $BACKUP/rcK.stock"
    echo "$(md5_of "$RCK")  rcK.stock" > "$BACKUP/rcK.stock.md5" || die "cannot write $BACKUP/rcK.stock.md5"
    log "saved $BACKUP/rcS.stock, rcK.stock and their .md5"

    # Restore package. Kobo's rcS runs `tar zxf /mnt/onboard/.kobo/KoboRoot.tgz -C /`, so member
    # names are relative to / ("./etc/init.d/rcS" or "etc/init.d/rcS" both land on /etc/init.d/rcS).
    STAGE=$BACKUP/stage.$$
    rm -rf "$STAGE"
    mkdir -p "$STAGE/etc/init.d" "$STAGE/check" || die "cannot create $STAGE"
    cp -p "$RCS_STOCK" "$STAGE/etc/init.d/rcS" || die "cannot stage rcS"
    cp -p "$RCK_STOCK" "$STAGE/etc/init.d/rcK" || die "cannot stage rcK"
    tar czf "$STAGE/KoboRoot.tgz" -C "$STAGE" ./etc/init.d/rcS ./etc/init.d/rcK || die "cannot build KoboRoot.tgz"
    gunzip -t "$STAGE/KoboRoot.tgz" || die "KoboRoot.tgz fails gunzip -t"
    LISTING=$(tar tzf "$STAGE/KoboRoot.tgz" | sed 's|^\./||' | sort | tr '\n' ' ')
    [ "$LISTING" = "etc/init.d/rcK etc/init.d/rcS " ] || die "KoboRoot.tgz members are not exactly rcS and rcK: $LISTING"
    [ "$(tar tzvf "$STAGE/KoboRoot.tgz" | grep -c '^-rwxr-xr-x')" = 2 ] || die "KoboRoot.tgz members are not both mode 755: $(tar tzvf "$STAGE/KoboRoot.tgz")"
    tar zxf "$STAGE/KoboRoot.tgz" -C "$STAGE/check" || die "KoboRoot.tgz does not extract"
    cmp "$STAGE/check/etc/init.d/rcS" "$RCS_STOCK" > /dev/null 2>&1 || die "KoboRoot.tgz extracts to something other than the stock rcS"
    cmp "$STAGE/check/etc/init.d/rcK" "$RCK_STOCK" > /dev/null 2>&1 || die "KoboRoot.tgz extracts to something other than the stock rcK"
    mv "$STAGE/KoboRoot.tgz" "$BACKUP/KoboRoot.tgz" || die "cannot place KoboRoot.tgz"
    rm -rf "$STAGE"
    log "built $BACKUP/KoboRoot.tgz (members: $LISTING, mode 755, extracts to stock rcS and rcK)"

    # --- The change: the scripts first, then rcK, then the rcS that calls them. ---
    mkdir -p "$GATE_DIR" || die "cannot create $GATE_DIR"
    chmod 755 "$GATE_DIR"
    install_script boot-gate.sh
    install_script reset-guard.sh
    sync

    mv "$NEWK" "$RCK" || die "cannot move the patched rcK into place"
    sync
    log "installed patched $RCK"
    mv "$NEW" "$RCS" || die "cannot move the patched rcS into place"
    sync
    log "installed patched $RCS"
    cmp "$RCS_STOCK" "$BACKUP/rcS.stock" > /dev/null 2>&1 || log "warning: rcS.stock copies differ"
    cmp "$RCK_STOCK" "$BACKUP/rcK.stock" > /dev/null 2>&1 || log "warning: rcK.stock copies differ"
    log "done. To undo: create $D/uninstall-boot and launch Folio (or use run-once-uninstall.sh with the hook), or copy $BACKUP/KoboRoot.tgz to /mnt/onboard/.kobo/KoboRoot.tgz and reboot."
}

main
