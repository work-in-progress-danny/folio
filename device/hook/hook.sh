#!/bin/sh
# Launcher run by udev (see 97-folio.rules). Returns immediately: the real work is in
# hook-run.sh, started detached (own session, empty environment, stdio on /dev/null) because
# udev gives RUN programs /dev/null for stdin/stdout/stderr and may kill them when it exits
# (KFMon issue #2). If env or setsid is missing, a plain backgrounded call is the fallback.
# HOOK_ROOT and HOOK_WAIT are test overrides, empty in production.
PATH=/sbin:/bin:/usr/sbin:/usr/bin
export PATH
HOOK_ROOT=${HOOK_ROOT:-}
HOOK_WAIT=${HOOK_WAIT:-60}
RUN=$HOOK_ROOT/usr/local/folio/hook-run.sh

if command -v env > /dev/null 2>&1 && command -v setsid > /dev/null 2>&1; then
    env -i PATH=/sbin:/bin:/usr/sbin:/usr/bin HOOK_ROOT="$HOOK_ROOT" HOOK_WAIT="$HOOK_WAIT" \
        setsid /bin/sh "$RUN" > /dev/null 2>&1 < /dev/null &
else
    /bin/sh "$RUN" > /dev/null 2>&1 < /dev/null &
fi
exit 0
