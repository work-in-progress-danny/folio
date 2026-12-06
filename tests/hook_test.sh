#!/bin/sh
# Host-side test of the root hook (device/hook/*, tools/make-hook-tgz.sh). The scripts run
# unchanged against fake trees (HOOK_ROOT); no root is needed and nothing outside scratch
# directories is touched, apart from target/hook/ which the build step writes.
# Run: sh tests/hook_test.sh
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$HERE/..
H=$REPO/device/hook
T=$(mktemp -d "${TMPDIR:-/tmp}/folio-hook-test.XXXXXX") || exit 1
cleanup() {
    pkill -f "$T/" 2> /dev/null
    chmod -R u+w "$T" 2> /dev/null
    rm -rf "$T"
}
trap cleanup EXIT
FAILS=0
PASS=0
ok() { PASS=$((PASS + 1)); }
bad() { FAILS=$((FAILS + 1)); echo "  FAIL: $*"; }
check() { if "$@" > /dev/null 2>&1; then ok; else bad "$*"; fi; }
nocheck() { if "$@" > /dev/null 2>&1; then bad "should fail: $*"; else ok; fi; }
has() { if grep -qF -- "$2" "$1" 2> /dev/null; then ok; else bad "$1 should contain '$2'"; fi; }
eq() { if [ "$1" = "$2" ]; then ok; else bad "$3: expected '$2', got '$1'"; fi; }

# fresh fake device tree in $1: the three installed files, tmp, proc/mounts
mkroot() {
    r=$1
    mkdir -p "$r/etc/udev/rules.d" "$r/usr/local/folio" "$r/tmp" "$r/proc" "$r/mnt/onboard"
    cp "$H/97-folio.rules" "$r/etc/udev/rules.d/"
    cp "$H/hook.sh" "$H/hook-run.sh" "$r/usr/local/folio/"
    echo "rootfs / ext4 rw 0 0" > "$r/proc/mounts"
}
mounted() { echo "/dev/mmcblk0p3 /mnt/onboard vfat rw 0 0" >> "$1/proc/mounts"; }
run() { HOOK_ROOT=$1 HOOK_WAIT=${2:-1} sh "$H/hook-run.sh" > /dev/null 2>&1; }
unlock() { rmdir "$1/tmp/folio-hook.lock"; }

# (a) no onboard mount within HOOK_WAIT=1
R=$T/a; mkroot "$R"; mkdir -p "$R/mnt/onboard/.adds/folio"
echo 'echo ran > /nonexistent-marker' > "$R/mnt/onboard/.adds/folio/run-once.sh"
run "$R" 1; eq $? 0 "(a) exit status"
eq "$(ls "$R/mnt/onboard/.adds/folio")" "run-once.sh" "(a) onboard untouched"

# (b) mounted but no .adds/folio
R=$T/b; mkroot "$R"; mounted "$R"
run "$R"; eq $? 0 "(b) exit status"
eq "$(ls -A "$R/mnt/onboard")" "" "(b) nothing written onboard"
check test -f "$R/usr/local/folio/hook.sh"

# (c) run-once.sh runs exactly once, original deleted before it runs
R=$T/c; mkroot "$R"; mounted "$R"; J=$R/mnt/onboard/.adds/folio; mkdir -p "$J"
cat > "$J/run-once.sh" <<JOB
if [ -e "$J/run-once.sh" ]; then echo "SOURCE STILL PRESENT"; else echo "source gone"; fi
echo "cwd=\$(pwd)"
echo ran >> "$R/ran.count"
echo "to stderr" >&2
JOB
run "$R"; eq $? 0 "(c) exit status"
eq "$(wc -l < "$R/ran.count" | tr -d ' ')" 1 "(c) ran exactly once"
has "$J/run-once.log" "source gone"
has "$J/run-once.log" "cwd=/"
has "$J/run-once.log" "to stderr"
has "$J/run-once.log" "# run-once.sh started"
has "$J/hook.log" "exit status 0"
check test ! -e "$J/run-once.sh"
check test ! -e "$R/tmp/folio-run-once.sh"

# (d) second invocation in the same boot does nothing
echo 'echo again >> "'"$R"'/ran.count"' > "$J/run-once.sh"
run "$R"
eq "$(wc -l < "$R/ran.count" | tr -d ' ')" 1 "(d) lock prevents rerun"
check test -f "$J/run-once.sh"

# (e) lock cleared, no job: does nothing
rm -f "$J/run-once.sh"; unlock "$R"; cp "$J/hook.log" "$T/e.before"
run "$R"; eq $? 0 "(e) exit status"
eq "$(wc -c < "$J/hook.log")" "$(wc -c < "$T/e.before")" "(e) hook.log unchanged"
check test -f "$R/usr/local/folio/hook.sh"

# (f) remove-hook wins over a job
R=$T/f; mkroot "$R"; mounted "$R"; J=$R/mnt/onboard/.adds/folio; mkdir -p "$J"
touch "$J/remove-hook"
echo 'echo ran > "'"$R"'/ran.marker"' > "$J/run-once.sh"
run "$R"; eq $? 0 "(f) exit status"
check test ! -e "$J/remove-hook"
check test ! -e "$R/etc/udev/rules.d/97-folio.rules"
check test ! -e "$R/usr/local/folio"
check test ! -e "$R/ran.marker"
check test -f "$J/run-once.sh"
has "$J/hook.log" "removed /usr/local/folio/hook-run.sh: 0"
has "$J/hook.log" "rmdir /usr/local/folio: 0"
check test -d "$R/etc/udev/rules.d"

# (g) failing job
R=$T/g; mkroot "$R"; mounted "$R"; J=$R/mnt/onboard/.adds/folio; mkdir -p "$J"
printf 'echo failing\nexit 7\n' > "$J/run-once.sh"
run "$R"
has "$J/hook.log" "exit status 7"
has "$J/run-once.log" "failing"

# (g2) log over 64 KiB starts afresh
R=$T/g2; mkroot "$R"; mounted "$R"; J=$R/mnt/onboard/.adds/folio; mkdir -p "$J"
dd if=/dev/zero bs=1024 count=70 2> /dev/null | tr '\0' 'x' > "$J/hook.log"
echo 'exit 0' > "$J/run-once.sh"
run "$R"
check test "$(wc -c < "$J/hook.log")" -lt 4096

# (h) hook.sh returns quickly even though hook-run.sh would wait
R=$T/h; mkroot "$R"
START=$(date +%s)
HOOK_ROOT=$R HOOK_WAIT=300 sh "$H/hook.sh" > /dev/null 2>&1 < /dev/null
RC=$?
END=$(date +%s)
eq "$RC" 0 "(h) hook.sh exit status"
check test $((END - START)) -lt 1
sleep 1
check test -d "$R/tmp/folio-hook.lock"   # the detached worker did start and is waiting
pkill -f "$R/" 2> /dev/null

# (i) syntax and bashism checks
for s in "$H/hook.sh" "$H/hook-run.sh" "$REPO/tools/make-hook-tgz.sh"; do
    check sh -n "$s"
    if command -v dash > /dev/null 2>&1; then check dash -n "$s"; fi
    case $s in */make-hook-tgz.sh) continue ;; esac   # Mac-side, embeds Python
    nocheck sh -c "grep -v '^[[:space:]]*#' '$s' | grep -E '\[\[|(^|[^\$])\(\(|<\(|(^|[ ;])(function|local|source) |\\$\{[A-Za-z_]+//|\\$\{[A-Za-z_]+:[0-9]'"
done
check grep -q '^KERNEL=="loop0", RUN+="/bin/sh /usr/local/folio/hook.sh"$' "$H/97-folio.rules"

# (j) tarball
check sh "$REPO/tools/make-hook-tgz.sh"
TGZ=$REPO/target/hook/KoboRoot.tgz
MAN=$REPO/target/hook/MANIFEST.txt
check gunzip -t "$TGZ"
check test "$(wc -c < "$TGZ")" -lt 16384
eq "$(tar tzf "$TGZ" | wc -l | tr -d ' ')" 3 "(j) entry count"
nocheck sh -c "tar tzf '$TGZ' | grep -E '/\$'"
nocheck sh -c "tar tzf '$TGZ' | grep -F '._'"
has "$MAN" "./etc/udev/rules.d/97-folio.rules mode=0644 owner=root:root"
has "$MAN" "./usr/local/folio/hook.sh mode=0755 owner=root:root"
has "$MAN" "./usr/local/folio/hook-run.sh mode=0755 owner=root:root"
has "$MAN" "KoboRoot.tgz size="
eq "$(grep -c 'sha256=' "$MAN")" 4 "(j) manifest lines"
has "$MAN" "$(shasum -a 256 "$TGZ" | cut -d' ' -f1)"
X=$T/extract; mkdir "$X"
COPYFILE_DISABLE=1 tar xzf "$TGZ" -C "$X"
eq "$(cd "$X" && find . -mindepth 1 | sort | tr '\n' ' ')" \
   "./etc ./etc/udev ./etc/udev/rules.d ./etc/udev/rules.d/97-folio.rules ./usr ./usr/local ./usr/local/folio ./usr/local/folio/hook-run.sh ./usr/local/folio/hook.sh " "(j) extracted tree"
eq "$(cd "$X" && find . -type f | wc -l | tr -d ' ')" 3 "(j) extracted files"
for f in etc/udev/rules.d/97-folio.rules usr/local/folio/hook.sh usr/local/folio/hook-run.sh; do
    cmp -s "$X/$f" "$H/$(basename "$f")" && ok || bad "(j) $f differs from source"
done
eq "$(python3 -I -c 'import os,sys;print("%o"%(os.stat(sys.argv[1]).st_mode&0o777))' "$X/usr/local/folio/hook.sh")" 755 "(j) hook.sh mode"
eq "$(python3 -I -c 'import os,sys;print("%o"%(os.stat(sys.argv[1]).st_mode&0o777))' "$X/etc/udev/rules.d/97-folio.rules")" 644 "(j) rules mode"

echo "hook_test: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
