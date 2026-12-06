#!/bin/sh
# Job for the root hook: copy this file to /mnt/onboard/.adds/folio/run-once.sh over USB and
# restart. hook-run.sh deletes that file, copies it to /tmp and runs the copy with / as the
# working directory and an almost empty environment (uninstall-boot.sh needs nothing from it).
# This job removes the boot takeover by running
# boot/uninstall-boot.sh from the Folio folder, appends the output to boot-install.log (as folio.sh
# does for the flag-file route) and prints it, so it also lands in run-once.log. Exit status:
# that of uninstall-boot.sh.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH
D=${FOLIO_DIR:-/mnt/onboard/.adds/folio}
OUT=${FOLIO_JOB_OUT:-/tmp/folio-run-once-uninstall.out}

echo "=== run-once-uninstall $(date)" > "$OUT"
sh "$D/boot/uninstall-boot.sh" >> "$OUT" 2>&1
RC=$?
echo "=== uninstall-boot.sh exited with $RC" >> "$OUT"
cat "$OUT" >> "$D/boot-install.log"
cat "$OUT"
rm -f "$OUT"
exit $RC
