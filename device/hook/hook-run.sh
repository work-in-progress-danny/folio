#!/bin/sh
# Worker for the Folio root hook, started detached by hook.sh as root. Does three things,
# at most once per boot, and nothing else (no network, nothing outside the paths below):
#   1. $J/remove-hook present: delete the flag and the three installed files. Takes priority.
#   2. else $J/run-once.sh present: delete it FIRST (so a hanging or crashing job can never
#      run twice), then run a copy of it with output to $J/run-once.log.
#   3. else nothing.
# $J is /mnt/onboard/.adds/folio. If that folder is absent the hook does nothing at all.
# Every step tolerates failure; there are no loops other than the bounded mount wait.
# The environment variables default to production values; tests override them.
PATH=$PATH:/sbin:/bin:/usr/sbin:/usr/bin
HOOK_ROOT=${HOOK_ROOT:-}
HOOK_WAIT=${HOOK_WAIT:-60}
R=$HOOK_ROOT
J=$R/mnt/onboard/.adds/folio
LOG=$J/hook.log
RULES=$R/etc/udev/rules.d/97-folio.rules
DIR=$R/usr/local/folio
LOCK=$R/tmp/folio-hook.lock
JOBTMP=$R/tmp/folio-run-once.sh

# Once per boot (/tmp is tmpfs); the loop0 event can fire several times.
mkdir "$LOCK" 2> /dev/null || exit 0

# Wait for the user partition (Kobo's start-up script mounts it before the late trigger).
i=0
while ! grep -q ' /mnt/onboard ' "$R/proc/mounts" 2> /dev/null; do
    i=$((i + 1))
    [ "$i" -gt "$HOOK_WAIT" ] && exit 0
    sleep 1
done

# Inert on a device without Folio's folder.
[ -d "$J" ] || exit 0

if [ -f "$LOG" ] && [ "$(wc -c < "$LOG" 2> /dev/null)" -gt 65536 ] 2> /dev/null; then
    : > "$LOG" 2> /dev/null
fi
log() { echo "$(date '+%Y-%m-%d %H:%M:%S') $*" >> "$LOG" 2> /dev/null; }

if [ -e "$J/remove-hook" ]; then
    log "remove-hook flag found"
    rm -f "$J/remove-hook" 2> /dev/null
    log "flag deleted: $?"
    for f in "$RULES" "$DIR/hook.sh" "$DIR/hook-run.sh"; do
        rm -f "$f" 2> /dev/null
        log "removed ${f#"$R"}: $?"
    done
    rmdir "$DIR" 2> /dev/null
    log "rmdir ${DIR#"$R"}: $?"
    exit 0
fi

if [ -f "$J/run-once.sh" ] && [ -s "$J/run-once.sh" ]; then
    if ! cp "$J/run-once.sh" "$JOBTMP" 2> /dev/null; then
        log "could not copy run-once.sh to ${JOBTMP#"$R"}; job left in place"
        exit 0
    fi
    rm -f "$J/run-once.sh" 2> /dev/null
    sync
    log "running run-once.sh (original deleted)"
    echo "# run-once.sh started $(date '+%Y-%m-%d %H:%M:%S')" > "$J/run-once.log" 2> /dev/null
    (cd / && /bin/sh "$JOBTMP") >> "$J/run-once.log" 2>&1 < /dev/null
    rc=$?
    log "run-once.sh exit status $rc"
    rm -f "$JOBTMP" 2> /dev/null
    sync
fi
exit 0
