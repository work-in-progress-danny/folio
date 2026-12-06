#!/bin/sh
# Host-side test of the exit-status decision in device/folio.sh (after_exit). folio.sh hard-codes
# device paths and commands, so only the decision function is exercised: the script is sourced
# with FOLIO_SH_SOURCE_ONLY=1, which makes it return right after defining the function. The
# wiring (what the launcher does on each answer) is checked by reading the script.
# Run: sh tests/folio_sh_test.sh      or      dash tests/folio_sh_test.sh
HERE=$(cd "$(dirname "$0")" && pwd)
SCRIPT=$HERE/../device/folio.sh
FAILS=0
PASS=0
ok() { PASS=$((PASS + 1)); }
bad() { FAILS=$((FAILS + 1)); echo "  FAIL: $*"; }
eq() { if [ "$1" = "$2" ]; then ok; else bad "$3: expected '$2', got '$1'"; fi; }
has() { if grep -qF -- "$2" "$1"; then ok; else bad "$1 should contain '$2'"; fi; }

FOLIO_SH_SOURCE_ONLY=1
. "$SCRIPT"
unset FOLIO_SH_SOURCE_ONLY
eq "$(type after_exit > /dev/null 2>&1 && echo yes)" yes "after_exit defined"
eq "$MAX_RELAUNCH" 3 "limit"

# RC BOOT CRASHES MOUNTED -> answer
t() { eq "$(after_exit "$1" "$2" "$3" "$4")" "$5" "after_exit $1 $2 $3 $4"; }

# BOOT=1, mounted: every count
for n in 0 1 2 3; do
    t 0 1 $n 1 clean
    t 42 1 $n 1 clean
    t 43 1 $n 1 reload
    t 44 1 $n 1 poweroff
done
for rc in 1 101 139; do
    t $rc 1 0 1 relaunch
    t $rc 1 1 1 relaunch
    t $rc 1 2 1 relaunch
    t $rc 1 3 1 kobo
    t $rc 1 9 1 kobo
done
# not mounted: never relaunch; the other answers do not depend on it
for n in 0 1 2 3; do
    t 101 1 $n 0 kobo
    t 139 1 $n 0 kobo
done
t 0 1 0 0 clean
t 44 1 0 0 poweroff
# BOOT=0 (menu launch): a crash goes to Kobo's software
for n in 0 1 2 3; do
    t 101 0 $n 1 kobo
    t 139 0 $n 1 kobo
done
t 0 0 0 1 clean
t 42 0 0 1 clean
t 43 0 0 1 reload
t 44 0 0 1 poweroff

# Wiring in folio.sh
has "$SCRIPT" 'ACTION=$(after_exit "$RC" "$BOOT" "$CRASHES" "$MOUNTED")'
has "$SCRIPT" 'CRASH_FILE=/tmp/folio-crashes'
has "$SCRIPT" '=== folio crashed with status $RC, relaunch $CRASHES of $MAX_RELAUNCH'
has "$SCRIPT" '=== folio crashed $MAX_RELAUNCH times since boot, handing over to Kobo'
has "$SCRIPT" 'exec /bin/sh "$D/folio.sh" --boot --reloaded'
# boot-count is raised only by the boot gate; folio.sh only ever writes 0 to it.
if grep -n 'boot-count' "$SCRIPT" | grep -v 'echo 0 >' | grep -v '^[0-9]*:#' | grep -v 'echo "=== boot: clean' | grep -q 'boot-count'; then
    bad "folio.sh must not raise boot-count"
else ok; fi
# The script itself still parses under the shell running this test.
if "${TEST_SH:-sh}" -n "$SCRIPT"; then ok; else bad "syntax"; fi

echo "$PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
