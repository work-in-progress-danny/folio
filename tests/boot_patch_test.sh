#!/bin/sh
# Host-side test of the boot takeover: device/boot/install-boot.sh, uninstall-boot.sh,
# reset-guard.sh and the two rc scripts they patch. Fixtures are the REAL scripts of the device:
#   tests/fixtures/rcS.stock  firmware 4.41.23145 rcS (from the probe log)
#   tests/fixtures/rcS.446    firmware 4.46 rcS, rcK.446 the 4.46 rcK (from a backup)
# There is no 4.41 rcK fixture, so the 4.41 runs use rcK.446 (rcK is patched independently of
# rcS; only the pairing is synthetic).
# The scripts run unchanged; FOLIO_* variables point them at scratch directories, so nothing
# outside the scratch directory is touched. The patched rcS and rcK are also EXECUTED in part
# against stub commands (needs bash: rcS uses `[ a == b ]`, which busybox ash has and dash lacks).
# Run: sh tests/boot_patch_test.sh      or      TEST_SH=dash dash tests/boot_patch_test.sh
HERE=$(cd "$(dirname "$0")" && pwd)
BOOT=$HERE/../device/boot
FX=$HERE/fixtures
SUT=$(command -v "${TEST_SH:-sh}")   # the shell the scripts under test run with
T=$(mktemp -d "${TMPDIR:-/tmp}/folio-boot-test.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
FAILS=0
PASS=0

ok() { PASS=$((PASS + 1)); }
bad() { FAILS=$((FAILS + 1)); echo "  FAIL: $*"; }
check() { if "$@" > /dev/null 2>&1; then ok "$*"; else bad "$*"; fi; }
md5f() { md5 -q "$1" 2> /dev/null || md5sum "$1" | cut -d' ' -f1; }
nlines() { if [ -e "$1" ]; then wc -l < "$1" | tr -d ' '; else echo 0; fi; }
mode_of() { ls -ln "$1" | awk '{print $1}'; }
indent() { sed 's/^/  | /'; }

L1='/usr/local/Kobo/hindenburg &'
L2='LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &'
GL='if [ $? != 0 ] || [ $FS_CORRUPT == 1 ] || [ $FORCE_FACTORY_RESET == 1 ]; then'
KL='dosfsck -a -w $(onboard_partition $PLATFORM)'
RCK_FX=$FX/rcK.446

echo "fixtures"
check test "$(md5f "$FX/rcS.stock")" = 5c6f31b95d4f90850dfe13e1dce8e1dc
check test "$(wc -c < "$FX/rcS.stock")" -eq 8562
check test "$(md5f "$FX/rcS.446")" = 6a55302941795d34931f1e1b0c6ce4fb
check test "$(wc -c < "$FX/rcS.446")" -eq 10147
check test "$(md5f "$RCK_FX")" = 476d39c08601b373cc4a7d25108825a0
check test "$(wc -c < "$RCK_FX")" -eq 736
for f in "$FX/rcS.stock" "$FX/rcS.446" "$RCK_FX"; do check sh -n "$f"; done
# The lines the patches key on occur exactly once in each fixture.
for f in "$FX/rcS.stock" "$FX/rcS.446"; do
    check test "$(grep -c -x -F -- "$L1" "$f")" = 1
    check test "$(grep -c -x -F -- "$L2" "$f")" = 1
    check test "$(grep -c -x -F -- "$GL" "$f")" = 1
done
check test "$(grep -c -x -F -- "$KL" "$RCK_FX")" = 1
check test "$(tail -n 1 "$RCK_FX")" = "$KL"

# --- stubs for PLATFORM/PRODUCT derivation (kobo_config.sh, ntx_hwconfig) ---
ST=$T/stubs
mkdir -p "$ST"
cat > "$ST/kobo_config.sh" << 'EOF'
#!/bin/sh
D=$(dirname "$0")
case $1 in
    --odm) cat "$D/odm" ;;
    '') cat "$D/base" ;;
esac
EOF
cat > "$ST/ntx_hwconfig" << 'EOF'
#!/bin/sh
D=$(dirname "$0")
echo "$*" >> "$D/ntx.calls"
cat "$D/cpu"
EOF
chmod 755 "$ST/kobo_config.sh" "$ST/ntx_hwconfig"
stubs() { echo "$1" > "$ST/base"; echo "$2" > "$ST/odm"; echo "$3" > "$ST/cpu"; rm -f "$ST/ntx.calls"; }

# setup NAME RCS_SOURCE RCK_SOURCE: a fake device under $T/NAME.
setup() {
    W=$T/$1
    rm -rf "$W"
    mkdir -p "$W/etc/init.d" "$W/folio"
    cp "$2" "$W/etc/init.d/rcS"
    cp "$3" "$W/etc/init.d/rcK"
    chmod 755 "$W/etc/init.d/rcS" "$W/etc/init.d/rcK"
    cp "$W/etc/init.d/rcS" "$W/orig"
    cp "$W/etc/init.d/rcK" "$W/origk"
}

ENVSET="PLATFORM=mt8113t-ntx PRODUCT=spaBW"
# run_script NAME SCRIPT: run an installer script against fake device NAME; output in $W/out.
run_script() {
    W=$T/$1
    # shellcheck disable=SC2086
    env $ENVSET \
        FOLIO_RCS=$W/etc/init.d/rcS FOLIO_RCS_STOCK=$W/etc/init.d/rcS.stock \
        FOLIO_RCK=$W/etc/init.d/rcK FOLIO_RCK_STOCK=$W/etc/init.d/rcK.stock \
        FOLIO_GATE_DIR=$W/gate FOLIO_DIR=$W/folio FOLIO_SRC=$BOOT \
        "$SUT" "$BOOT/$2" > "$W/out" 2>&1
}

# Failed install: it must have changed nothing at all.
unchanged() { # NAME
    check cmp "$T/$1/orig" "$T/$1/etc/init.d/rcS"
    check cmp "$T/$1/origk" "$T/$1/etc/init.d/rcK"
    check test ! -e "$T/$1/etc/init.d/rcS.stock"
    check test ! -e "$T/$1/etc/init.d/rcK.stock"
    check test ! -e "$T/$1/etc/init.d/rcS.folio-new"
    check test ! -e "$T/$1/etc/init.d/rcS.folio-gate"
    check test ! -e "$T/$1/etc/init.d/rcK.folio-new"
    check test ! -e "$T/$1/gate"
    check test ! -e "$T/$1/folio/boot-stock"
    check test ! -e "$T/$1/folio/boot-backup"
}

# refuse NAME RCS RCK WHAT: install on a device with these (broken) files must fail with an
# error, naming WHAT, and change nothing.
refuse() {
    setup "$1" "$2" "$3"
    run_script "$1" install-boot.sh
    check test $? -ne 0
    check grep -q "ERROR" "$T/$1/out"
    [ -z "$4" ] || check grep -q "$4" "$T/$1/out"
    unchanged "$1"
}

# ------------------------------------------------------------------------------------------
# The install / uninstall cases, once per rcS version.
# ------------------------------------------------------------------------------------------
suite() { # VER RCS_FIXTURE
    V=$1
    RCS_FX=$2
    echo "== firmware rcS $V (rcK: $(basename "$RCK_FX"))"

    echo "($V a) clean install: three exact diffs, nothing else changed"
    setup a "$RCS_FX" "$RCK_FX"
    run_script a install-boot.sh
    check test $? -eq 0
    W=$T/a
    # The whole rcS diff (gate hunk + reset guard hunk) and the whole rcK diff are compared with
    # the expected text: any other changed byte would show up here.
    case $V in
        446) cat > "$T/exp.rcs" << 'EOF'
@@ -183,5 +183,5 @@
 [ ! -s /usr/local/Kobo/pickel ] && FORCE_FACTORY_RESET=1
 /usr/local/Kobo/pickel should-factory-reset
-if [ $? != 0 ] || [ $FS_CORRUPT == 1 ] || [ $FORCE_FACTORY_RESET == 1 ]; then
+if /usr/local/folio/reset-guard.sh $? $FS_CORRUPT $FORCE_FACTORY_RESET $ONBOARD_PARTITION; then
 	case $PRODUCT_BASE_NAME in
 		kraken|phoenix)
@@ -339,6 +339,10 @@
 rm /mnt/onboard/.kobo/sickel_frozen

-/usr/local/Kobo/hindenburg &
-LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
+if [ -x /usr/local/folio/boot-gate.sh ] && /usr/local/folio/boot-gate.sh; then
+	:
+else
+	/usr/local/Kobo/hindenburg &
+	LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
+fi
 [ $PLATFORM != freescale ] && rm -rf /dev/mmcblk1* && udevadm trigger &
 [ -e /drivers/$PLATFORM/misc/lowmem.ko ] && insmod /drivers/$PLATFORM/misc/lowmem.ko &
EOF
        ;;
        441) cat > "$T/exp.rcs" << 'EOF'
@@ -139,5 +139,5 @@
 [ ! -s /usr/local/Kobo/pickel ] && FORCE_FACTORY_RESET=1
 /usr/local/Kobo/pickel should-factory-reset
-if [ $? != 0 ] || [ $FS_CORRUPT == 1 ] || [ $FORCE_FACTORY_RESET == 1 ]; then
+if /usr/local/folio/reset-guard.sh $? $FS_CORRUPT $FORCE_FACTORY_RESET $ONBOARD_PARTITION; then
 	case $PRODUCT in
 		kraken|phoenix)
@@ -292,6 +292,10 @@
 rm /mnt/onboard/.kobo/sickel_frozen

-/usr/local/Kobo/hindenburg &
-LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
+if [ -x /usr/local/folio/boot-gate.sh ] && /usr/local/folio/boot-gate.sh; then
+	:
+else
+	/usr/local/Kobo/hindenburg &
+	LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
+fi
 [ $PLATFORM != freescale ] && rm -rf /dev/mmcblk1* && udevadm trigger &
 [ -e /drivers/$PLATFORM/misc/lowmem.ko ] && insmod /drivers/$PLATFORM/misc/lowmem.ko &
EOF
        ;;
    esac
    cat > "$T/exp.rck" << 'EOF'
@@ -28,3 +28,3 @@
 kill -SIGSTOP `pidof sickel`
 umount -a -r
-dosfsck -a -w $(onboard_partition $PLATFORM)
+grep -q ' /mnt/onboard ' /proc/mounts || dosfsck -a -w $(onboard_partition $PLATFORM)
EOF
    # diff -U2, header lines dropped, trailing blanks of a context line trimmed on both sides.
    diff -u -U2 "$W/orig" "$W/etc/init.d/rcS" | tail -n +3 | sed "s/ *$//" > "$T/act.rcs"
    diff -u -U2 "$W/origk" "$W/etc/init.d/rcK" | tail -n +3 | sed "s/ *$//" > "$T/act.rck"
    sed "s/ *$//" "$T/exp.rcs" > "$T/exp.rcs.n"
    sed "s/ *$//" "$T/exp.rck" > "$T/exp.rck.n"
    check cmp "$T/exp.rcs.n" "$T/act.rcs"
    check cmp "$T/exp.rck.n" "$T/act.rck"
    echo "  --- rcS: gate patch and reset guard patch (diff -U2 of rcS $V):"
    indent < "$T/act.rcs"
    echo "  --- rcK (diff -U2):"
    indent < "$T/act.rck"
    check sh -n "$W/etc/init.d/rcS"
    check sh -n "$W/etc/init.d/rcK"
    check test "$(nlines "$W/etc/init.d/rcS")" -eq "$(($(nlines "$RCS_FX") + 4))"
    check test "$(nlines "$W/etc/init.d/rcK")" -eq "$(nlines "$RCK_FX")"
    check test "$(mode_of "$W/etc/init.d/rcS")" = "$(mode_of "$W/orig")"
    check test "$(mode_of "$W/etc/init.d/rcK")" = "$(mode_of "$W/origk")"
    # The stock copies and backups are the originals.
    check cmp "$W/etc/init.d/rcS.stock" "$RCS_FX"
    check cmp "$W/etc/init.d/rcK.stock" "$RCK_FX"
    check cmp "$W/folio/boot-backup/rcS.stock" "$RCS_FX"
    check cmp "$W/folio/boot-backup/rcK.stock" "$RCK_FX"
    check test "$(cut -d' ' -f1 "$W/folio/boot-backup/rcS.stock.md5")" = "$(md5f "$RCS_FX")"
    check test "$(cut -d' ' -f1 "$W/folio/boot-backup/rcK.stock.md5")" = "$(md5f "$RCK_FX")"
    check test -e "$W/folio/boot-stock"
    # Exactly the two scripts in the gate folder, executable, equal to the sources.
    check test "$(ls "$W/gate" | tr '\n' ' ')" = "boot-gate.sh reset-guard.sh "
    check test -x "$W/gate/boot-gate.sh"
    check test -x "$W/gate/reset-guard.sh"
    check cmp "$W/gate/boot-gate.sh" "$BOOT/boot-gate.sh"
    check cmp "$W/gate/reset-guard.sh" "$BOOT/reset-guard.sh"
    # Restore package: exactly rcS and rcK, both 755, extracting to the stock files.
    check test "$(tar tzf "$W/folio/boot-backup/KoboRoot.tgz" | sed 's|^\./||' | sort | tr '\n' ' ')" = "etc/init.d/rcK etc/init.d/rcS "
    check test "$(tar tzvf "$W/folio/boot-backup/KoboRoot.tgz" | wc -l | tr -d ' ')" = 2
    check test "$(tar tzvf "$W/folio/boot-backup/KoboRoot.tgz" | grep -c '^-rwxr-xr-x')" = 2
    tar tzvf "$W/folio/boot-backup/KoboRoot.tgz" | indent
    mkdir "$W/extract"
    tar zxf "$W/folio/boot-backup/KoboRoot.tgz" -C "$W/extract"
    check cmp "$W/extract/etc/init.d/rcS" "$RCS_FX"
    check cmp "$W/extract/etc/init.d/rcK" "$RCK_FX"
    check test ! -e "$W/folio/boot-backup/stage.*"

    echo "($V b) second install: already installed, nothing changes"
    cp "$W/etc/init.d/rcS" "$W/after1"
    cp "$W/etc/init.d/rcK" "$W/after1k"
    ls -lR "$W/gate" "$W/folio" | grep -v '^total' > "$W/tree1"
    run_script a install-boot.sh
    check test $? -eq 0
    check grep -q "already installed" "$W/out"
    check cmp "$W/after1" "$W/etc/init.d/rcS"
    check cmp "$W/after1k" "$W/etc/init.d/rcK"
    ls -lR "$W/gate" "$W/folio" | grep -v '^total' > "$W/tree2"
    check cmp "$W/tree1" "$W/tree2"
    # Fully installed but the guard is gone from the gate folder: reported, not "fixed".
    rm "$W/gate/reset-guard.sh"
    run_script a install-boot.sh
    check test $? -ne 0
    check grep -q "reset-guard.sh is missing" "$W/out"
    check cmp "$W/after1" "$W/etc/init.d/rcS"

    echo "($V c) old gate-only install: refused, nothing changed, 'uninstall first'"
    setup old "$RCS_FX" "$RCK_FX"
    # rcS as the previous installer left it: gate block only.
    awk -v l1="$L1" -v l2="$L2" '
        $0 == l1 { print "if [ -x /usr/local/folio/boot-gate.sh ] && /usr/local/folio/boot-gate.sh; then"; print "\t:"; print "else"; print "\t" l1; print "\t" l2; print "fi"; skip = 1; next }
        skip == 1 { skip = 0; next }
        { print }' "$RCS_FX" > "$T/old/etc/init.d/rcS"
    chmod 755 "$T/old/etc/init.d/rcS"
    cp "$T/old/etc/init.d/rcS" "$T/old/orig"
    mkdir -p "$T/old/gate"
    cp "$BOOT/boot-gate.sh" "$T/old/gate/"
    cp "$RCS_FX" "$T/old/etc/init.d/rcS.stock"
    run_script old install-boot.sh
    check test $? -ne 0
    check grep -q "uninstall first" "$T/old/out"
    check cmp "$T/old/orig" "$T/old/etc/init.d/rcS"
    check cmp "$T/old/origk" "$T/old/etc/init.d/rcK"
    check test ! -e "$T/old/etc/init.d/rcK.stock"
    check test ! -e "$T/old/gate/reset-guard.sh"
    check test ! -e "$T/old/folio/boot-stock"
    check test ! -e "$T/old/folio/boot-backup"
    # ... and the new uninstaller removes that old install (rcK was never patched).
    run_script old uninstall-boot.sh
    check test $? -eq 0
    check cmp "$RCS_FX" "$T/old/etc/init.d/rcS"
    check cmp "$RCK_FX" "$T/old/etc/init.d/rcK"
    check test ! -e "$T/old/gate"
    # Any other half-patched mix is refused too (rcK patched, rcS not).
    setup half "$RCS_FX" "$RCK_FX"
    sed '$d' "$RCK_FX" > "$T/half/etc/init.d/rcK"
    printf '%s\n' "grep -q ' /mnt/onboard ' /proc/mounts || $KL" >> "$T/half/etc/init.d/rcK"
    cp "$T/half/etc/init.d/rcK" "$T/half/origk"
    run_script half install-boot.sh
    check test $? -ne 0
    check grep -q "partly patched" "$T/half/out"
    check cmp "$T/half/orig" "$T/half/etc/init.d/rcS"
    check test ! -e "$T/half/folio/boot-stock"

    echo "($V d) a patch line missing, twice, or misplaced: refuse, nothing changed"
    grep -v -x -F -- "$L1" "$RCS_FX" > "$T/x.rcs"
    refuse d1 "$T/x.rcs" "$RCK_FX" "exactly once"
    grep -v -x -F -- "$L2" "$RCS_FX" > "$T/x.rcs"
    refuse d2 "$T/x.rcs" "$RCK_FX" "exactly once"
    grep -v -x -F -- "$GL" "$RCS_FX" > "$T/x.rcs"
    refuse d3 "$T/x.rcs" "$RCK_FX" "exactly once"
    sed '$d' "$RCK_FX" > "$T/x.rck"
    refuse d4 "$RCS_FX" "$T/x.rck" "exactly once"
    { cat "$RCS_FX"; echo "$L1"; } > "$T/x.rcs"
    refuse d5 "$T/x.rcs" "$RCK_FX" "exactly once"
    { cat "$RCS_FX"; echo "$GL"; } > "$T/x.rcs"
    refuse d6 "$T/x.rcs" "$RCK_FX" "exactly once"
    { cat "$RCK_FX"; echo "$KL"; } > "$T/x.rck"
    refuse d7 "$RCS_FX" "$T/x.rck" "exactly once"
    # L1 and L2 once each but not adjacent.
    awk -v l1="$L1" '$0 == l1 { print; print "echo between"; next } { print }' "$RCS_FX" > "$T/x.rcs"
    refuse d8 "$T/x.rcs" "$RCK_FX" "directly follow"
    # The rcK line once, but not the last line.
    { cat "$RCK_FX"; echo 'echo after'; } > "$T/x.rck"
    refuse d9 "$RCS_FX" "$T/x.rck" "not the last line"
    # No rcK at all.
    setup d10 "$RCS_FX" "$RCK_FX"
    rm "$T/d10/etc/init.d/rcK"
    run_script d10 install-boot.sh
    check test $? -ne 0
    check grep -q "rcK not found" "$T/d10/out"
    check cmp "$T/d10/orig" "$T/d10/etc/init.d/rcS"
    check test ! -e "$T/d10/etc/init.d/rcS.stock"
    check test ! -e "$T/d10/gate"
    check test ! -e "$T/d10/folio/boot-stock"
    # A stale rcK.stock that differs from rcK.
    setup d11 "$RCS_FX" "$RCK_FX"
    echo '# other' > "$T/d11/etc/init.d/rcK.stock"
    run_script d11 install-boot.sh
    check test $? -ne 0
    check grep -q "rcK.stock exists and differs" "$T/d11/out"
    check cmp "$T/d11/orig" "$T/d11/etc/init.d/rcS"
    check cmp "$T/d11/origk" "$T/d11/etc/init.d/rcK"
    check test ! -e "$T/d11/etc/init.d/rcS.stock"
    check test ! -e "$T/d11/gate"
    check test ! -e "$T/d11/folio/boot-stock"
    # No newline at the end of rcK.
    printf '%s' "$(cat "$RCK_FX")" > "$T/x.rck"
    refuse d12 "$RCS_FX" "$T/x.rck" "newline"

    echo "($V e) wrong device: refuse, nothing changed"
    stubs spaBW '' mt8113t
    ENVSET="PLATFORM=mt8113t-ntx PRODUCT=spaBWX"
    refuse e1 "$RCS_FX" "$RCK_FX" "PRODUCT is not spaBW"
    ENVSET="PLATFORM=freescale PRODUCT=spaBW"
    refuse e2 "$RCS_FX" "$RCK_FX" "PLATFORM is not"
    ENVSET="PLATFORM=mt8113t-ntx PRODUCT=spaBW FOLIO_KOBO_CONFIG=$ST/kobo_config.sh"
    stubs spaColour '' mt8113t
    refuse e3 "$RCS_FX" "$RCK_FX" "not spaBW"
    # 4.46 PRODUCT = base + ODM. spaBWTPV is fine on a board whose ODM is TPV, not otherwise.
    stubs spaBW '' mt8113t
    ENVSET="PLATFORM=mt8113t-ntx PRODUCT=spaBWTPV FOLIO_KOBO_CONFIG=$ST/kobo_config.sh"
    refuse e4 "$RCS_FX" "$RCK_FX" "PRODUCT is not spaBW"
    stubs spaBW TPV mt8113t
    setup e5 "$RCS_FX" "$RCK_FX"
    run_script e5 install-boot.sh
    check test $? -eq 0
    check grep -q "PRODUCT=spaBWTPV" "$T/e5/out"
    ENVSET="PLATFORM=mt8113t-ntx PRODUCT=spaBW"

    echo "($V f) PLATFORM/PRODUCT unset (root hook): derived with the stub commands"
    stubs spaBW '' mt8113t
    ENVSET="-u PLATFORM -u PRODUCT FOLIO_KOBO_CONFIG=$ST/kobo_config.sh FOLIO_NTX_HWCONFIG=$ST/ntx_hwconfig"
    setup f1 "$RCS_FX" "$RCK_FX"
    run_script f1 install-boot.sh
    check test $? -eq 0
    check grep -q "PLATFORM=mt8113t-ntx PRODUCT=spaBW" "$T/f1/out"
    check grep -q "PLATFORM was unset, derived" "$T/f1/out"
    check test "$(cat "$ST/ntx.calls")" = "-S 1 -p /dev/mmcblk0p6 CPU"
    check grep -q "reset-guard.sh" "$T/f1/etc/init.d/rcS"
    # With an ODM name, as on boards where kobo_config.sh --odm prints one.
    stubs spaBW TPV mt8113t
    setup f2 "$RCS_FX" "$RCK_FX"
    run_script f2 install-boot.sh
    check test $? -eq 0
    check grep -q "PRODUCT=spaBWTPV" "$T/f2/out"
    # CPU unknown: PLATFORM stays empty, refuse.
    stubs spaBW '' ''
    refuse f3 "$RCS_FX" "$RCK_FX" "PLATFORM is not"
    # Other board: refuse.
    stubs spaColour '' mt8113t
    refuse f4 "$RCS_FX" "$RCK_FX" "PRODUCT is not spaBW"
    ENVSET="PLATFORM=mt8113t-ntx PRODUCT=spaBW"

    echo "($V g) uninstall: byte-identical stock files, the root hook's files stay"
    run_script a install-boot.sh   # a has the guard removed above: reinstall cleanly
    setup g "$RCS_FX" "$RCK_FX"
    run_script g install-boot.sh
    check test $? -eq 0
    echo '# hook' > "$T/g/gate/hook.sh"
    echo '# hook-run' > "$T/g/gate/hook-run.sh"
    run_script g uninstall-boot.sh
    check test $? -eq 0
    check cmp "$RCS_FX" "$T/g/etc/init.d/rcS"
    check cmp "$RCK_FX" "$T/g/etc/init.d/rcK"
    check test "$(mode_of "$T/g/etc/init.d/rcS")" = "$(mode_of "$T/g/orig")"
    check test "$(mode_of "$T/g/etc/init.d/rcK")" = "$(mode_of "$T/g/origk")"
    check test ! -e "$T/g/gate/boot-gate.sh"
    check test ! -e "$T/g/gate/reset-guard.sh"
    check test -f "$T/g/gate/hook.sh"
    check test -f "$T/g/gate/hook-run.sh"
    check test "$(ls "$T/g/gate" | tr '\n' ' ')" = "hook-run.sh hook.sh "
    check test "$(cat "$T/g/gate/hook.sh")" = '# hook'
    run_script g uninstall-boot.sh
    check test $? -eq 0
    check cmp "$RCS_FX" "$T/g/etc/init.d/rcS"
    check test -f "$T/g/gate/hook.sh"
    # Without hook files the folder goes.
    setup g2 "$RCS_FX" "$RCK_FX"
    run_script g2 install-boot.sh
    run_script g2 uninstall-boot.sh
    check test $? -eq 0
    check cmp "$RCS_FX" "$T/g2/etc/init.d/rcS"
    check cmp "$RCK_FX" "$T/g2/etc/init.d/rcK"
    check test ! -e "$T/g2/gate"
    # With the stock copies gone, the md5-checked backups are used.
    run_script g2 install-boot.sh
    rm -f "$T/g2/etc/init.d/rcS.stock" "$T/g2/etc/init.d/rcK.stock"
    run_script g2 uninstall-boot.sh
    check test $? -eq 0
    check cmp "$RCS_FX" "$T/g2/etc/init.d/rcS"
    check cmp "$RCK_FX" "$T/g2/etc/init.d/rcK"
    # A corrupted rcS backup is refused ...
    run_script g2 install-boot.sh
    rm -f "$T/g2/etc/init.d/rcS.stock"
    echo '# corrupted' >> "$T/g2/folio/boot-backup/rcS.stock"
    run_script g2 uninstall-boot.sh
    check test $? -ne 0
    # ... and so is a corrupted rcK backup, with NOTHING restored or removed (rcS still patched).
    setup g3 "$RCS_FX" "$RCK_FX"
    run_script g3 install-boot.sh
    cp "$T/g3/etc/init.d/rcS" "$T/g3/patched.rcS"
    cp "$T/g3/etc/init.d/rcK" "$T/g3/patched.rcK"
    rm -f "$T/g3/etc/init.d/rcK.stock"
    echo '# corrupted' >> "$T/g3/folio/boot-backup/rcK.stock"
    run_script g3 uninstall-boot.sh
    check test $? -ne 0
    check cmp "$T/g3/patched.rcS" "$T/g3/etc/init.d/rcS"
    check cmp "$T/g3/patched.rcK" "$T/g3/etc/init.d/rcK"
    check test -x "$T/g3/gate/boot-gate.sh"
    check test -x "$T/g3/gate/reset-guard.sh"
}

suite 446 "$FX/rcS.446"
suite 441 "$FX/rcS.stock"

# ------------------------------------------------------------------------------------------
echo "reset-guard.sh (unit, stub mount/umount/sleep)"
G=$T/guard
mkdir -p "$G"
cat > "$G/mount" << 'EOF'
#!/bin/sh
echo "$*" >> "$FOLIO_GT/mount.calls"
N=$(wc -l < "$FOLIO_GT/mount.calls" | tr -d ' ')
[ "$N" -le "$(cat "$FOLIO_GT/mount.fail")" ] && exit 32
exit 0
EOF
cat > "$G/umount" << 'EOF'
#!/bin/sh
echo "$*" >> "$FOLIO_GT/umount.calls"
exit 0
EOF
cat > "$G/sleep" << 'EOF'
#!/bin/sh
echo "$*" >> "$FOLIO_GT/sleep.calls"
EOF
chmod 755 "$G/mount" "$G/umount" "$G/sleep"
: > "$G/proc-mounts"
# guard FAILS ARGS...: run the guard with the first N mount calls failing; status in $RC.
guard() {
    rm -f "$G/mount.calls" "$G/umount.calls" "$G/sleep.calls" "$G/log"
    echo "$1" > "$G/mount.fail"
    shift
    FOLIO_GT=$G FOLIO_MOUNT=$G/mount FOLIO_UMOUNT=$G/umount FOLIO_SLEEP=$G/sleep \
        FOLIO_GUARD_LOG=$G/log FOLIO_PROC_MOUNTS=$G/proc-mounts FOLIO_ONBOARD=$G/mnt \
        "$SUT" "$BOOT/reset-guard.sh" "$@" > "$G/stdout" 2>&1
    RC=$?
}
P=/dev/mmcblk0p12
guard 0 0 0 0 $P
check test $RC -eq 1
check test ! -e "$G/mount.calls"
check test ! -e "$G/log"
check test ! -s "$G/stdout"
for CASE in "1 0 0" "0 1 0" "0 0 1" "1 1 1" "255 0 0"; do
    set -- $CASE
    guard 0 "$1" "$2" "$3" $P
    check test $RC -eq 1
    check test "$(nlines "$G/mount.calls")" = 1
    check test "$(cat "$G/mount.calls")" = "-t vfat -o ro $P $G/mnt"
    check test "$(cat "$G/umount.calls")" = "$G/mnt"
    check test "$(nlines "$G/log")" = 1
    check grep -q "pickel=$1 fs_corrupt=$2 force=$3 " "$G/log"
    check grep -q "no reset prompt" "$G/log"
    check grep -q '([A-Z][a-z][a-z] ' "$G/log"
    check test ! -e "$G/sleep.calls"
done
echo "  log line: $(cat "$G/log")"
# The second try works.
guard 1 1 0 0 $P
check test $RC -eq 1
check test "$(nlines "$G/mount.calls")" = 2
check test "$(nlines "$G/sleep.calls")" = 1
check test "$(cat "$G/sleep.calls")" = 1
# The third works.
guard 2 1 0 0 $P
check test $RC -eq 1
check test "$(nlines "$G/mount.calls")" = 3
check test "$(nlines "$G/sleep.calls")" = 2
# All three fail: exit 0, exactly 3 attempts, 1 s between them, nothing unmounted.
guard 99 1 0 0 $P
check test $RC -eq 0
check test "$(nlines "$G/mount.calls")" = 3
check test "$(nlines "$G/sleep.calls")" = 2
check test "$(sort -u "$G/sleep.calls")" = 1
check test ! -e "$G/umount.calls"
check grep -q "reset prompt" "$G/log"
check grep -q "fs_corrupt=0" "$G/log"
guard 99 0 1 0 $P
check test $RC -eq 0
check test "$(nlines "$G/mount.calls")" = 3
guard 99 0 0 1 $P
check test $RC -eq 0
check test "$(nlines "$G/mount.calls")" = 3
# Already mounted: exit 1 and no mount attempt at all.
echo "$P $G/mnt vfat rw 0 0" | sed "s| $G/mnt | $G/mnt |" > "$G/proc-mounts"
sed "s|^\([^ ]*\) \([^ ]*\) |\1 \2 |" "$G/proc-mounts" > /dev/null
guard 99 1 1 1 $P
check test $RC -eq 1
check test ! -e "$G/mount.calls"
check grep -q "already mounted" "$G/log"
: > "$G/proc-mounts"
# Bad arguments: exit 1 without trying anything, whatever the flags.
guard 99
check test $RC -eq 1
guard 99 1 1 1
check test $RC -eq 1
guard 99 1 1 1 $P extra
check test $RC -eq 1
guard 99 x 1 1 $P
check test $RC -eq 1
guard 99 '' 1 1 $P
check test $RC -eq 1
guard 99 1 2 1 $P
check test $RC -eq 1
guard 99 1 1 -1 $P
check test $RC -eq 1
guard 99 1 1 1 mmcblk0p12
check test $RC -eq 1
guard 99 1 1 1 ''
check test $RC -eq 1
guard 99 -1 1 1 $P
check test $RC -eq 1
check test ! -e "$G/mount.calls"
# Fail direction: with the guard missing the shell's `if` is false (see the harness below).
"$SUT" -c 'if /nonexistent/reset-guard.sh 1 1 1 /dev/x; then echo prompt; else echo carry-on; fi' > "$G/o" 2> /dev/null
check test "$(cat "$G/o")" = carry-on
# The guard never writes to the device: no redirection into $4, no write commands.
check test "$(grep -v '^ *#' "$BOOT/reset-guard.sh" | grep -c -E '\bdd\b|mkfs|fsck|>>? *"?\$4|of=')" = 0

# ------------------------------------------------------------------------------------------
# Execution harness: run the patched REGION of rcS (FORCE_FACTORY_RESET=0 ... the fi that
# closes the reset block) and the patched TAIL of rcK against stub commands.
# ------------------------------------------------------------------------------------------
HSH=$(command -v bash)
if [ -z "$HSH" ]; then
    echo "execution harness: SKIPPED (bash not found; rcS needs [ a == b ])"
else
echo "execution harness (run by $HSH)"
H=$T/h
STUB=$H/stub
mkdir -p "$STUB" "$H/guard"
# The commands rcS calls in the region. State and settings through files in $H.
cat > "$STUB/dosfsck" << 'EOF'
#!/bin/sh
echo "$*" >> "$H/dosfsck.calls"
N=$(wc -l < "$H/dosfsck.calls" | tr -d ' ')
[ "$N" -le "$DOSFSCK_FAILS" ] && exit 1
exit 0
EOF
cat > "$STUB/pickel" << 'EOF'
#!/bin/sh
echo "pickel $*" >> "$H/rec"
[ "$1" = should-factory-reset ] && exit "$PICKEL_RC"
exit 0
EOF
cat > "$STUB/zcat" << 'EOF'
#!/bin/sh
echo "zcat $*" >> "$H/rec"
EOF
cat > "$STUB/sleep" << 'EOF'
#!/bin/sh
exit 0
EOF
cat > "$STUB/reboot" << 'EOF'
#!/bin/sh
echo reboot >> "$H/rec"
EOF
cat > "$STUB/ntx_hwconfig" << 'EOF'
#!/bin/sh
exit 0
EOF
cat > "$STUB/mount" << 'EOF'
#!/bin/sh
echo "$*" >> "$H/mount.calls"
[ "$MOUNT_OK" = 1 ]
EOF
cat > "$STUB/umount" << 'EOF'
#!/bin/sh
echo "umount $*" >> "$H/umount.calls"
exit 0
EOF
cat > "$STUB/dd" << 'EOF'
#!/bin/sh
exit 0
EOF
cat > "$STUB/pidof" << 'EOF'
#!/bin/sh
exit 0
EOF
chmod 755 "$STUB"/*

# region_script RCS OUT PICKEL_DIR GUARD_DIR: OUT = harness around the region of RCS, with the
# absolute paths of the pickel binary and the guard rewritten to the stubs / scratch folder.
region_script() {
    awk '
        /^FORCE_FACTORY_RESET=0$/ { on = 1 }
        on { print }
        on && /^fi$/ { exit }' "$1" > "$H/region.raw"
    {
        echo 'PATH=$STUB:$PATH'
        echo 'PLATFORM=mt8113t-ntx; PRODUCT=spaBW; PRODUCT_BASE_NAME=spaBW; PREFIX=spaBW-'
        echo 'ONBOARD_PARTITION=/dev/mmcblk0p12; UBOOT_RECOVERY=11'
        echo 'write_uboot_env() { echo "write_uboot_env $*" >> "$H/rec"; }'
        sed -e "s|/usr/local/Kobo/pickel|$3/pickel|g" -e "s|/usr/local/folio/reset-guard.sh|$4/reset-guard.sh|g" "$H/region.raw"
        echo 'echo CARRY_ON >> "$H/rec"'
    } > "$2"
}

# run_region SCRIPT DOSFSCK_FAILS PICKEL_RC MOUNT_OK
run_region() {
    rm -f "$H/rec" "$H/dosfsck.calls" "$H/mount.calls" "$H/umount.calls" "$H/glog"
    H=$H STUB=$STUB DOSFSCK_FAILS=$2 PICKEL_RC=$3 MOUNT_OK=$4 \
        FOLIO_MOUNT=$STUB/mount FOLIO_UMOUNT=$STUB/umount FOLIO_SLEEP=$STUB/sleep \
        FOLIO_GUARD_LOG=$H/glog FOLIO_PROC_MOUNTS=$H/proc-empty FOLIO_ONBOARD=$H/mnt \
        "$HSH" "$1" > "$H/stdout" 2>&1
}
: > "$H/proc-empty"
cp "$STUB/pickel" "$H/pickel.ok"

for V in 446 441; do
    if [ $V = 446 ]; then RCS_FX=$FX/rcS.446; else RCS_FX=$FX/rcS.stock; fi
    echo "  rcS $V: patched region, guard installed"
    setup hx "$RCS_FX" "$RCK_FX"
    run_script hx install-boot.sh
    cp "$T/hx/etc/init.d/rcS" "$H/rcS.patched"
    cp "$BOOT/reset-guard.sh" "$H/guard/reset-guard.sh"
    chmod 755 "$H/guard/reset-guard.sh"
    region_script "$H/rcS.patched" "$H/region.sh" "$STUB" "$H/guard"
    check grep -q "reset-guard.sh" "$H/region.sh"
    # Control: the STOCK region, same stubs: a failing dosfsck offers the reset even though the
    # partition mounts (the bug being fixed).
    region_script "$RCS_FX" "$H/region.stock.sh" "$STUB" "$H/guard"
    run_region "$H/region.stock.sh" 4 0 1
    check grep -q "write_uboot_env mt8113t-ntx 11" "$H/rec"
    check grep -q "^reboot" "$H/rec"
    check test "$(nlines "$H/dosfsck.calls")" = 4

    # healthy
    run_region "$H/region.sh" 0 0 1
    check test "$(nlines "$H/dosfsck.calls")" = 1
    check grep -q CARRY_ON "$H/rec"
    check test "$(grep -c -E 'write_uboot_env|showpic|reboot' "$H/rec")" = 0
    check test ! -e "$H/mount.calls"
    check test ! -e "$H/glog"
    # dosfsck fails 4 times, partition mounts: no prompt, recovery never selected
    run_region "$H/region.sh" 4 0 1
    check test "$(nlines "$H/dosfsck.calls")" = 4
    check grep -q CARRY_ON "$H/rec"
    check test "$(grep -c -E 'write_uboot_env|showpic|reboot|wait-for-hit' "$H/rec")" = 0
    check test "$(nlines "$H/mount.calls")" = 1
    check grep -q "fs_corrupt=1" "$H/glog"
    # pickel non-zero, partition mounts
    run_region "$H/region.sh" 0 3 1
    check grep -q CARRY_ON "$H/rec"
    check test "$(grep -c -E 'write_uboot_env|showpic|reboot' "$H/rec")" = 0
    check grep -q "pickel=3 fs_corrupt=0" "$H/glog"
    # dosfsck fails 4 times and the partition does not mount: the prompt path is reached
    run_region "$H/region.sh" 4 0 0
    check grep -q "pickel showpic" "$H/rec"
    check grep -q "pickel wait-for-hit" "$H/rec"
    check grep -q "write_uboot_env mt8113t-ntx 11" "$H/rec"
    check grep -q "^reboot" "$H/rec"
    check test "$(grep -c CARRY_ON "$H/rec")" = 0
    check test "$(nlines "$H/mount.calls")" = 3
    # pickel missing (FORCE_FACTORY_RESET=1): same two outcomes
    mkdir -p "$H/nopickel"
    region_script "$H/rcS.patched" "$H/region.np.sh" "$H/nopickel" "$H/guard"
    : > "$H/nopickel/pickel"
    run_region "$H/region.np.sh" 0 0 1
    check grep -q CARRY_ON "$H/rec"
    check test "$(grep -c -E 'write_uboot_env|reboot' "$H/rec")" = 0
    check grep -q "force=1" "$H/glog"
    run_region "$H/region.np.sh" 0 0 0
    check grep -q "write_uboot_env" "$H/rec"
    # guard file absent: carry on booting, never reset (even with every flag set)
    region_script "$H/rcS.patched" "$H/region.ng.sh" "$STUB" "$H/noguard"
    run_region "$H/region.ng.sh" 4 1 0
    check grep -q CARRY_ON "$H/rec"
    check test "$(grep -c -E 'write_uboot_env|showpic|reboot' "$H/rec")" = 0
    # guard present but broken (syntax error, and an empty file with the exec bit)
    mkdir -p "$H/badguard"
    printf '#!/bin/sh\nif then fi (\n' > "$H/badguard/reset-guard.sh"; chmod 755 "$H/badguard/reset-guard.sh"
    region_script "$H/rcS.patched" "$H/region.bg.sh" "$STUB" "$H/badguard"
    run_region "$H/region.bg.sh" 4 1 0
    check grep -q CARRY_ON "$H/rec"
    check test "$(grep -c -E 'write_uboot_env|reboot' "$H/rec")" = 0
    printf '#!/bin/sh\nkill -SEGV $$\n' > "$H/badguard/reset-guard.sh"
    run_region "$H/region.bg.sh" 4 1 0
    check grep -q CARRY_ON "$H/rec"
done
# Pin down the empty-guard case separately: an EMPTY executable file exits 0 under sh (an empty
# script succeeds), which would show the prompt. That is why install-boot.sh checks the
# installed guard with cmp against the (non-empty, sh -n checked) source.
printf '' > "$H/badguard/reset-guard.sh"
run_region "$H/region.bg.sh" 4 1 0
echo "  note: an EMPTY guard file exits 0 (prompt offered: $(grep -c write_uboot_env "$H/rec")); the installer cmp-verifies the installed guard against the source"

echo "  rcK tail: patched vs stock"
setup hk "$FX/rcS.446" "$RCK_FX"
run_script hk install-boot.sh
rck_script() { # RCK OUT
    sed -e "s|/proc/mounts|$H/proc-mounts|g" "$1" > "$2"
}
rck_script "$T/hk/etc/init.d/rcK" "$H/rcK.patched.sh"
rck_script "$RCK_FX" "$H/rcK.stock.sh"
run_rck() { # SCRIPT
    rm -f "$H/dosfsck.calls" "$H/umount.calls"
    H=$H STUB=$STUB DOSFSCK_FAILS=0 PATH=$STUB:$PATH "$HSH" "$1" > "$H/stdout" 2>&1
}
echo "$P /mnt/onboard vfat rw 0 0" | sed "s|^\(.*\) /mnt/onboard \(.*\)$|\1 /mnt/onboard \2|" > "$H/proc-mounts"
run_rck "$H/rcK.patched.sh"
check test ! -e "$H/dosfsck.calls"
check test "$(nlines "$H/umount.calls")" = 1
: > "$H/proc-mounts"
run_rck "$H/rcK.patched.sh"
check test "$(nlines "$H/dosfsck.calls")" = 1
check test "$(cat "$H/dosfsck.calls")" = "-a -w /dev/mmcblk0p3"
# the other mounts do not count: only ' /mnt/onboard '
echo "tmpfs /tmp tmpfs rw 0 0" > "$H/proc-mounts"
echo "/dev/x /mnt/onboard2 vfat rw 0 0" >> "$H/proc-mounts"
run_rck "$H/rcK.patched.sh"
check test "$(nlines "$H/dosfsck.calls")" = 1
# control: the stock rcK checks even with /mnt/onboard mounted
echo "$P /mnt/onboard vfat rw 0 0" > "$H/proc-mounts"
run_rck "$H/rcK.stock.sh"
check test "$(nlines "$H/dosfsck.calls")" = 1
fi

echo "scripts"
for f in "$BOOT"/*.sh "$HERE/../device/folio.sh" "$HERE/../device/nickel.sh"; do check sh -n "$f"; done
check test -f "$BOOT/run-once-install.sh"
check test -f "$BOOT/run-once-uninstall.sh"
check grep -q 'boot/install-boot.sh' "$BOOT/run-once-install.sh"
check grep -q 'boot/uninstall-boot.sh' "$BOOT/run-once-uninstall.sh"

# run-once jobs, as the hook runs them: cwd /, empty environment, scratch Folio folder.
echo "run-once jobs"
J=$T/job
mkdir -p "$J/folio/boot"
cp "$BOOT"/*.sh "$J/folio/boot/"
cat > "$J/folio/boot/install-boot.sh" << 'EOF'
#!/bin/sh
echo "fake install ran, PLATFORM=[$PLATFORM]"
exit 3
EOF
(cd / && env -i PATH=/usr/bin:/bin FOLIO_DIR=$J/folio FOLIO_JOB_OUT=$J/out "$SUT" "$BOOT/run-once-install.sh" > "$J/stdout" 2>&1)
check test $? -eq 3
check grep -q "fake install ran, PLATFORM=\[\]" "$J/stdout"
check grep -q "install-boot.sh exited with 3" "$J/stdout"
check grep -q "fake install ran" "$J/folio/boot-install.log"
check test ! -e "$J/out"
cat > "$J/folio/boot/uninstall-boot.sh" << 'EOF'
#!/bin/sh
echo "fake uninstall ran"
EOF
(cd / && env -i PATH=/usr/bin:/bin FOLIO_DIR=$J/folio FOLIO_JOB_OUT=$J/out "$SUT" "$BOOT/run-once-uninstall.sh" > "$J/stdout" 2>&1)
check test $? -eq 0
check grep -q "uninstall-boot.sh exited with 0" "$J/folio/boot-install.log"
# deploy.sh copies device/boot/* to the Folio folder, so the new scripts ship with it.
check grep -q 'cp -X device/boot/\*' "$HERE/../deploy.sh"

echo "$PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
