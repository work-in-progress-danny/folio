#!/bin/sh
# Host-side test of device/boot/install-boot.sh and uninstall-boot.sh against the REAL rcS of the
# device (tests/fixtures/rcS.stock, firmware 4.41.23145, extracted from the probe log).
# The scripts run unchanged; FOLIO_* variables point them at scratch directories, so nothing
# outside the scratch directory is touched. Run: sh tests/boot_patch_test.sh
HERE=$(cd "$(dirname "$0")" && pwd)
BOOT=$HERE/../device/boot
FIXTURE=$HERE/fixtures/rcS.stock
T=$(mktemp -d "${TMPDIR:-/tmp}/folio-boot-test.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
FAILS=0
PASS=0

ok() { PASS=$((PASS + 1)); }
bad() { FAILS=$((FAILS + 1)); echo "  FAIL: $*"; }
check() { if "$@" > /dev/null 2>&1; then ok "$*"; else bad "$*"; fi; }

# setup NAME RCS_SOURCE: a fake device under $T/NAME.
setup() {
    W=$T/$1
    mkdir -p "$W/etc/init.d" "$W/folio"
    cp "$2" "$W/etc/init.d/rcS"
    chmod 755 "$W/etc/init.d/rcS"
    cp "$W/etc/init.d/rcS" "$W/orig"
}

# run_script NAME SCRIPT: run an installer script against fake device NAME; output in $W/out.
run_script() {
    W=$T/$1
    PLATFORM=mt8113t-ntx PRODUCT=spaBW \
        FOLIO_RCS=$W/etc/init.d/rcS FOLIO_RCS_STOCK=$W/etc/init.d/rcS.stock \
        FOLIO_GATE_DIR=$W/gate FOLIO_DIR=$W/folio FOLIO_SRC=$BOOT \
        sh "$BOOT/$2" > "$W/out" 2>&1
}

echo "fixture"
check test "$(md5 -q "$FIXTURE" 2> /dev/null || md5sum "$FIXTURE" | cut -d' ' -f1)" = 5c6f31b95d4f90850dfe13e1dce8e1dc
check test "$(wc -c < "$FIXTURE")" -eq 8562
check sh -n "$FIXTURE"

echo "(a) real rcS: exactly the intended hunk, sh -n passes"
setup a "$FIXTURE"
run_script a install-boot.sh
check test $? -eq 0
cat > "$T/expected.diff" << 'EOF'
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
diff -u -U2 "$W/orig" "$W/etc/init.d/rcS" | tail -n +3 | sed "s/ *$//" > "$T/actual.diff"
sed "s/ *$//" "$T/expected.diff" > "$T/expected.norm" && mv "$T/expected.norm" "$T/expected.diff"  # a context line that is only a space
check cmp "$T/expected.diff" "$T/actual.diff"
echo "  --- unified diff produced by the installer (context 2):"
sed 's/^/  | /' "$T/actual.diff"
check sh -n "$W/etc/init.d/rcS"
check cmp "$W/etc/init.d/rcS.stock" "$FIXTURE"
check cmp "$W/folio/boot-backup/rcS.stock" "$FIXTURE"
check test -e "$W/folio/boot-stock"
check test -x "$W/gate/boot-gate.sh"
check cmp "$W/gate/boot-gate.sh" "$BOOT/boot-gate.sh"
check test "$(tar tzf "$W/folio/boot-backup/KoboRoot.tgz" | sed 's|^\./||')" = etc/init.d/rcS
tar tzvf "$W/folio/boot-backup/KoboRoot.tgz" | sed 's/^/  | /'
mkdir "$W/extract"
tar zxf "$W/folio/boot-backup/KoboRoot.tgz" -C "$W/extract"
check cmp "$W/extract/etc/init.d/rcS" "$FIXTURE"
# Everything before the hunk and after it is byte-identical: line counts.
check test "$(wc -l < "$W/etc/init.d/rcS")" -eq "$(($(wc -l < "$FIXTURE") + 4))"
# Second run: already installed, exit 0, nothing changes.
cp "$W/etc/init.d/rcS" "$W/after1"
run_script a install-boot.sh
check test $? -eq 0
check grep -q "already installed" "$W/out"
check cmp "$W/after1" "$W/etc/init.d/rcS"
echo "(d) already patched rcS (second run above): reported 'already installed'"

# One line of rcS changed to make the install fail: it must change nothing at all.
unchanged() { # NAME
    check cmp "$T/$1/orig" "$T/$1/etc/init.d/rcS"
    check test ! -e "$T/$1/etc/init.d/rcS.stock"
    check test ! -e "$T/$1/etc/init.d/rcS.folio-new"
    check test ! -e "$T/$1/gate"
    check test ! -e "$T/$1/folio/boot-stock"
    check test ! -e "$T/$1/folio/boot-backup"
}

echo "(b) a launch line missing: abort, nothing changed"
grep -v -x -F '/usr/local/Kobo/hindenburg &' "$FIXTURE" > "$T/rcS.noline1"
setup b1 "$T/rcS.noline1"
run_script b1 install-boot.sh
check test $? -ne 0
check grep -q ERROR "$T/b1/out"
unchanged b1
grep -v -x -F 'LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &' "$FIXTURE" > "$T/rcS.noline2"
setup b2 "$T/rcS.noline2"
run_script b2 install-boot.sh
check test $? -ne 0
unchanged b2

echo "(c) a launch line twice: abort, nothing changed"
{ cat "$FIXTURE"; echo '/usr/local/Kobo/hindenburg &'; } > "$T/rcS.twice"
setup c1 "$T/rcS.twice"
run_script c1 install-boot.sh
check test $? -ne 0
check grep -q "exactly once" "$T/c1/out"
unchanged c1
# Lines present once each but not adjacent.
awk '$0=="/usr/local/Kobo/hindenburg &" {print; print "echo between"; next} {print}' "$FIXTURE" > "$T/rcS.gap"
setup c2 "$T/rcS.gap"
run_script c2 install-boot.sh
check test $? -ne 0
unchanged c2
# Wrong device: refuse.
setup w "$FIXTURE"
W=$T/w
PLATFORM=mt8113t-ntx PRODUCT=spaBWX FOLIO_RCS=$W/etc/init.d/rcS FOLIO_RCS_STOCK=$W/etc/init.d/rcS.stock \
    FOLIO_GATE_DIR=$W/gate FOLIO_DIR=$W/folio FOLIO_SRC=$BOOT sh "$BOOT/install-boot.sh" > "$W/out" 2>&1
check test $? -ne 0
unchanged w

echo "(e) uninstall round-trips to byte-identical stock"
run_script a uninstall-boot.sh
check test $? -eq 0
check cmp "$FIXTURE" "$T/a/etc/init.d/rcS"
check test ! -e "$T/a/gate"
check test "$(ls -ln "$T/a/etc/init.d/rcS" | awk '{print $1}')" = "$(ls -ln "$T/a/orig" | awk '{print $1}')"
run_script a uninstall-boot.sh
check test $? -eq 0
check cmp "$FIXTURE" "$T/a/etc/init.d/rcS"
# With rcS.stock gone, the backup copy (md5 checked) is used.
run_script a install-boot.sh
rm -f "$T/a/etc/init.d/rcS.stock"
run_script a uninstall-boot.sh
check test $? -eq 0
check cmp "$FIXTURE" "$T/a/etc/init.d/rcS"
# A corrupted backup is refused.
run_script a install-boot.sh
rm -f "$T/a/etc/init.d/rcS.stock"
echo '# corrupted' >> "$T/a/folio/boot-backup/rcS.stock"
run_script a uninstall-boot.sh
check test $? -ne 0

echo "scripts"
for f in "$BOOT"/*.sh "$HERE/../device/folio.sh" "$HERE/../device/nickel.sh"; do check sh -n "$f"; done

echo "$PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
