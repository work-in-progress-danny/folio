#!/bin/sh
# Host-side test of device/probe.sh. The script runs unchanged against a fake system tree
# (PROBE_ROOT / PROBE_DEV point at a scratch directory); stub commands (ifconfig, dmesg,
# ntx_hwconfig, busybox, sha256sum, plus trap stubs for mount, kill, ...) come first on PATH.
# Nothing outside the scratch directory is touched and no root is needed.
# Run: sh tests/probe_test.sh
HERE=$(cd "$(dirname "$0")" && pwd)
PROBE=$HERE/../device/probe.sh
T=$(mktemp -d "${TMPDIR:-/tmp}/folio-probe-test.XXXXXX") || exit 1
trap 'chmod -R u+w "$T" 2>/dev/null; rm -rf "$T"' EXIT
FAILS=0
PASS=0

ok() { PASS=$((PASS + 1)); }
bad() { FAILS=$((FAILS + 1)); echo "  FAIL: $*"; }
check() { if "$@" > /dev/null 2>&1; then ok; else bad "$*"; fi; }
has() { if grep -qF -- "$2" "$1"; then ok; else bad "$1 should contain '$2'"; fi; }
hasre() { if grep -qE -- "$2" "$1"; then ok; else bad "$1 should match '$2'"; fi; }
lacks() { if grep -qF -- "$2" "$1"; then bad "$1 should not contain '$2'"; else ok; fi; }
eq() { if [ "$1" = "$2" ]; then ok; else bad "$3: expected '$2', got '$1'"; fi; }

FAKE_SERIAL=N4180TESTSERIAL99
FAKE_MAC=aa:bb:cc:11:22:33
SECRET=SECRETPASSWORD

# ---- stub commands --------------------------------------------------------------------
BIN=$T/bin
mkdir -p "$BIN"
mkstub() { printf '#!/bin/sh\n%s\n' "$2" > "$BIN/$1"; chmod 755 "$BIN/$1"; }
mkstub ifconfig 'echo "wlan0     Link encap:Ethernet  HWaddr '"$FAKE_MAC"'"; echo "          inet addr:10.0.0.5"'
mkstub dmesg 'echo "[    0.000000] Booting Linux on physical CPU 0x0"; echo "[    0.500000] secure boot: verification enabled"; echo "[    0.600000] mmc0: wlan mac '"$FAKE_MAC"' serialno='"$FAKE_SERIAL"'"; echo "[    1.000000] nothing special"'
mkstub sha256sum 'shasum -a 256 "$@"'
mkstub busybox 'if [ "$1" = --list ]; then printf "cat\nls\ndd\nwget\n"; else echo "BusyBox v1.31 multi-call binary"; fi'
mkstub ntx_hwconfig 'echo "$*" >> "'"$T"'/ntx.calls"; case "$4" in CPU) echo mt8113t;; PCB) echo 99;; esac'
# trap stubs: anything that must never be run
for c in mount umount insmod rmmod kill killall mkfs.ext4 mkfs.vfat fsck reboot poweroff; do
    mkstub "$c" 'echo "$0 $*" >> "'"$T"'/DANGER"'
done

# ---- fake system tree -----------------------------------------------------------------
# mkdev FILE MAGIC-HEX OFFSET [SIZE]: a fake block device of SIZE bytes (default 70000), zero
# filled, with the hex bytes MAGIC at OFFSET.
mkdev() {
    mkdir -p "$(dirname "$1")"
    dd if=/dev/zero of="$1" bs=1 count=0 seek="${4:-70000}" 2> /dev/null
    _i=0
    _h=$2
    while [ -n "$_h" ]; do
        _b=$(echo "$_h" | cut -c 1-2)
        _h=$(echo "$_h" | cut -c 3-)
        printf "\\$(printf '%03o' "0x$_b")" | dd of="$1" bs=1 seek=$(($3 + _i)) conv=notrunc 2> /dev/null
        _i=$((_i + 1))
    done
}
mkpart() { # DISK NAME START SIZE
    p=$FAKE/sys/block/mmcblk0/mmcblk0p$1
    mkdir -p "$p"
    echo "$3" > "$p/start"
    echo "$4" > "$p/size"
    printf 'MAJOR=179\nMINOR=%s\nDEVNAME=mmcblk0p%s\nPARTNAME=%s\n' "$1" "$1" "$2" > "$p/uevent"
}
build_fake() {
    FAKE=$1
    mkdir -p "$FAKE/proc/device-tree/chosen" "$FAKE/sys/block/mmcblk0" "$FAKE/dev" "$FAKE/etc/init.d" \
        "$FAKE/mnt/onboard/.kobo" "$FAKE/etc/wpa_supplicant" "$FAKE/sbin" "$FAKE/bin" \
        "$FAKE/sys/class/net" "$FAKE/drivers" "$FAKE/proc/1" "$FAKE/usr/local/Kobo"
    echo "Linux version 4.14.141 (fake@build) #1 SMP PREEMPT" > "$FAKE/proc/version"
    echo "bootargs fake" > "$FAKE/proc/cmdline"
    printf 'root=/dev/mmcblk0p2 androidboot.serialno=%s rw\n' "$FAKE_SERIAL" > "$FAKE/proc/cmdline"
    printf '123.45 100.00\n' > "$FAKE/proc/uptime"
    printf 'MemTotal: 262144 kB\nMemFree: 1 kB\n' > "$FAKE/proc/meminfo"
    printf 'processor : 0\n' > "$FAKE/proc/cpuinfo"
    printf 'init\n' > "$FAKE/proc/1/comm"
    printf 'major minor #blocks name\n 179 0 100 mmcblk0\n' > "$FAKE/proc/partitions"
    printf '/dev/root / ext4 rw,relatime 0 0\n/dev/mmcblk0p3 /mnt/onboard vfat rw 0 0\n' > "$FAKE/proc/mounts"
    printf 'Kobo Clara BW\0' > "$FAKE/proc/device-tree/model"
    printf 'kobo,clara\0mediatek,mt8113\0' > "$FAKE/proc/device-tree/compatible"
    printf 'console=ttyS0\0' > "$FAKE/proc/device-tree/chosen/bootargs"
    printf '\001\002\003\377\376' > "$FAKE/proc/device-tree/chosen/blob"
    echo 262144 > "$FAKE/sys/block/mmcblk0/size"
    echo 0 > "$FAKE/sys/block/mmcblk0/ro"
    mkpart 1 BOOTIMG 2048 128
    mkpart 2 KERNELZ 4096 128
    mkpart 3 ROOTFS 8192 128
    mkdir -p "$FAKE/sys/block/mmcblk0boot0" "$FAKE/sys/block/mmcblk0boot1"
    for n in boot0 boot1; do
        echo 8192 > "$FAKE/sys/block/mmcblk0$n/size"
        echo 1 > "$FAKE/sys/block/mmcblk0$n/ro"
        echo 1 > "$FAKE/sys/block/mmcblk0$n/force_ro"
    done
    mkdev "$FAKE/dev/mmcblk0" 4546492050415254 512 600000
    mkdev "$FAKE/dev/mmcblk0boot0" 454d4d435f424f4f54 0
    mkdev "$FAKE/dev/mmcblk0boot1" 00 0
    mkdev "$FAKE/dev/mmcblk0p1" 414e44524f494421 0
    mkdev "$FAKE/dev/mmcblk0p2" 1f8b 0
    mkdev "$FAKE/dev/mmcblk0p3" 53ef 1080
    printf 'ntx root script\nmkdir /tmp\nrestore defaults\n' > "$FAKE/etc/init.d/rcS"
    printf '#!/bin/sh\necho other\n' > "$FAKE/etc/init.d/S99other"
    printf '::sysinit:/etc/init.d/rcS\n' > "$FAKE/etc/inittab"
    printf '#!/bin/sh\n# factory reset helper\n' > "$FAKE/bin/kobo_config.sh"
    printf '%s,3.0.0,4.41.23145,00000000-0000-0000-0000-000000000000\n' "$FAKE_SERIAL" > "$FAKE/mnt/onboard/.kobo/version"
    printf 'ctrl_interface=/var/run\nnetwork={\n ssid="home"\n psk="%s"\n}\nnetwork={\n ssid="x"\n}\n' "$SECRET" > "$FAKE/etc/wpa_supplicant/wpa_supplicant.conf"
    printf 'network={\n psk="%s"\n}\n' "$SECRET" > "$FAKE/mnt/onboard/.kobo/wpa_supplicant.conf"
    printf 'kobo.sqlite fake\n' > "$FAKE/mnt/onboard/.kobo/KoboReader.sqlite"
    printf 'fake ko' > "$FAKE/drivers/wlan.ko"
    ln -s /sbin/init.real "$FAKE/sbin/init"
    : > "$FAKE/sbin/dhcpcd"
}
snapshot() { # DIR: listing with sizes, link targets and checksums
    (cd "$1" && find . | LC_ALL=C sort | while IFS= read -r f; do
        if [ -L "$f" ]; then echo "L $f $(readlink "$f")"
        elif [ -d "$f" ]; then echo "D $f"
        else echo "F $f $(wc -c < "$f" | tr -d ' ') $(cksum < "$f")"; fi
    done)
}

# run_probe FAKE OUTBASE [extra PATH dir]: sets RC, OUTDIR (last stdout line) and ERR.
run_probe() {
    _pre=$BIN
    [ -n "$3" ] && _pre=$3:$BIN
    OUTTXT=$T/stdout
    PROBE_ROOT=$1 PROBE_DEV=$1/dev PATH=$_pre:$PATH sh "$PROBE" "$2" > "$OUTTXT" 2> "$T/stderr"
    RC=$?
    OUTDIR=$(tail -n 1 "$OUTTXT")
}

# ---- (a) full fake tree ---------------------------------------------------------------
echo "(a) full fake tree"
build_fake "$T/fake"
snapshot "$T/fake" > "$T/before"
run_probe "$T/fake" "$T/out"
eq "$RC" 0 "(a) exit code"
check test -d "$OUTDIR"
check test -f "$OUTDIR/report.txt"
check test -d "$OUTDIR/raw"
case $OUTDIR in "$T/out/probe-"*) ok ;; *) bad "output dir name: $OUTDIR" ;; esac
REP=$OUTDIR/report.txt
for s in identity boot-arguments storage-layout raw-headers signed-boot-and-recovery \
    startup-and-reset-scripts kernel-and-drivers userland network summary; do
    has "$REP" "==== $s ===="
done
has "$REP" '$ uname -a'
has "$REP" '[exit 0]'
# magics land on the right partitions (summary table, name column from PARTNAME)
hasre "$REP" '^BOOTIMG +2048 +0\.0? *[0-9.]* +ANDROID!'
hasre "$REP" '^KERNELZ +4096 .* gzip'
hasre "$REP" '^ROOTFS +8192 .* ext'
hasre "$REP" '^disk header magic: GPT'
hasre "$REP" '^--- mmcblk0boot0 .*'
has "$REP" 'magic: EMMC_BOOT'
has "$REP" 'magic: ANDROID!'
has "$REP" 'magic: gzip'
has "$REP" 'total disk size: 128.00 MiB'
has "$REP" 'rootfs is read-write'
# raw copies: exactly 64 KiB, identical to the first 64 KiB of the source
for n in mmcblk0 mmcblk0boot0 mmcblk0boot1 mmcblk0p1 mmcblk0p2 mmcblk0p3; do
    eq "$(wc -c < "$OUTDIR/raw/$n.bin" | tr -d ' ')" 65536 "raw/$n.bin size"
    head -c 65536 "$T/fake/dev/$n" > "$T/head.ref"
    if cmp -s "$T/head.ref" "$OUTDIR/raw/$n.bin"; then ok; else bad "raw/$n.bin differs from source"; fi
done
check test -s "$OUTDIR/raw/dmesg.txt"
# summary: dmesg hints and failed sections
has "$REP" 'signed-boot keywords in dmesg: YES'
has "$REP" 'secure boot: verification enabled'
has "$REP" 'sections with at least one failed command:'
# privacy
if grep -rF "$SECRET" "$OUTDIR" > /dev/null 2>&1; then bad "$SECRET found in output"; else ok; fi
if grep -rF "$FAKE_SERIAL" "$OUTDIR" > /dev/null 2>&1; then bad "serial found in output"; else ok; fi
has "$REP" 'field 1: <serial>'
has "$REP" '<serial>,3.0.0'
has "$REP" '/etc/wpa_supplicant/wpa_supplicant.conf: present'
has "$REP" '$ grep -c network= '
lacks "$REP" 'ssid='
lacks "$REP" 'KoboReader.sqlite'
# MAC masked, first three octets kept
has "$REP" 'aa:bb:cc:xx:xx:xx'
lacks "$REP" "$FAKE_MAC"
lacks "$OUTDIR/raw/dmesg.txt" "$FAKE_MAC"
# only the documented ntx_hwconfig read form
eq "$(sort "$T/ntx.calls" | tr '\n' ';')" "-s -p $T/fake/dev/mmcblk0 CPU;-s -p $T/fake/dev/mmcblk0 PCB;" "ntx_hwconfig calls"
# trap stubs never ran, nothing in the fake tree changed
check test ! -e "$T/DANGER"
snapshot "$T/fake" > "$T/after"
if cmp -s "$T/before" "$T/after"; then ok; else bad "fake tree changed"; diff "$T/before" "$T/after" | head -n 10; fi
# the output dir holds only report.txt and raw/
eq "$(ls -A "$OUTDIR" | tr '\n' ' ')" "raw report.txt " "output dir contents"
# stderr carries progress, stdout only the directory
eq "$(wc -l < "$OUTTXT" | tr -d ' ')" 1 "stdout is one line"
echo "$OUTDIR" > "$T/a.outdir"

# ---- (b) empty fake tree --------------------------------------------------------------
echo "(b) empty tree: everything missing"
mkdir -p "$T/empty"
run_probe "$T/empty" "$T/out-empty"
eq "$RC" 0 "(b) exit code"
check test -f "$OUTDIR/report.txt"
has "$OUTDIR/report.txt" "==== summary ===="
hasre "$OUTDIR/report.txt" '^sections with at least one failed command: .*identity'
lacks "$OUTDIR/report.txt" 'failed command: none'
has "$OUTDIR/report.txt" 'signed-boot keywords in dmesg: YES' # the dmesg stub still answers
check test ! -e "$T/DANGER"

# ---- (c) unwritable output dir --------------------------------------------------------
echo "(c) unwritable OUTDIR"
: > "$T/afile"
run_probe "$T/fake" "$T/afile/sub"
check test "$RC" -ne 0
if [ "$(id -u)" -ne 0 ]; then
    mkdir "$T/ro"
    chmod 555 "$T/ro"
    run_probe "$T/fake" "$T/ro/out"
    check test "$RC" -ne 0
    chmod 755 "$T/ro"
fi

# ---- (d) free-space guard -------------------------------------------------------------
echo "(d) under 64 MiB free: refuse to start"
mkdir -p "$T/lowdf"
printf '#!/bin/sh\necho "Filesystem 1024-blocks Used Available Capacity Mounted on"\necho "/dev/x 100000 99000 1000 99%% /"\n' > "$T/lowdf/df"
chmod 755 "$T/lowdf/df"
run_probe "$T/fake" "$T/out-low" "$T/lowdf"
check test "$RC" -ne 0
check test -z "$(ls "$T/out-low" 2> /dev/null)"

# ---- (e) lint of probe.sh -------------------------------------------------------------
echo "(e) lint"
grep -v '^[[:space:]]*#' "$PROBE" > "$T/probe.code"
lintfail() { # DESCRIPTION REGEX
    if grep -nE -- "$2" "$T/probe.code" > "$T/lint.out"; then bad "lint: $1"; cat "$T/lint.out"; else ok; fi
}
lintfail "of= pointing at a device" 'of=/dev'
lintfail "of= pointing at ${D}" 'of="?\$D'
lintfail "redirect into /dev other than /dev/null" '>>? */dev/([^n]|n[^u])'
lintfail "redirect into /sys or /proc" '>>? *"?(\$R)?/(sys|proc)'
lintfail "mount, mkfs, insmod, rmmod, kill and friends in command position" \
    '(^|[;&|(`]|[[:space:]](then|do|else))[[:space:]]*(sudo[[:space:]]+)?(mkfs[a-z.0-9]*|mkswap|fsck[a-z.0-9]*|mount|umount|insmod|rmmod|modprobe|kill|killall|pkill|reboot|poweroff|swapon|losetup|chmod|chown|mv|cp|tee|ln)([[:space:]]|$)'
# every redirection target is the output directory (variables set from $OUT) or /dev/null or an fd
sed -n 's/.*[^0-9<]\{0,1\}\(>>\{0,1\}\) *\(&[12]\|"[^"]*"\|[^ ;|&)]*\).*/\2/p' "$T/probe.code" > "$T/targets"
bad_targets=$(grep -vE '^("\$(REPORT|TMP|TMP2|LIST|PARTS|TABLE|SBM|BBL|RAW|_dest)(/[^"]*)?"|/dev/null|&[12])$' "$T/targets" | grep -v '^$')
if [ -z "$bad_targets" ]; then ok; else bad "lint: unexpected redirection targets: $bad_targets"; fi
# dd: every invocation names count=
lintfail "dd without count=" '(run|runc [0-9]+|exec_cmd) dd [^c]*$'
echo
echo "$PASS checks passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
