#!/bin/sh
# Job for the root hook: copy this file to /mnt/onboard/.adds/folio/run-once.sh over USB and
# restart. hook-run.sh deletes that file, copies it to /tmp and runs the copy with / as the
# working directory and an almost empty environment (no PLATFORM or PRODUCT: install-boot.sh
# derives them the way rcS does). This job installs the boot takeover by running
# boot/install-boot.sh from the Folio folder, appends the output to boot-install.log (as folio.sh
# does for the flag-file route) and prints it, so it also lands in run-once.log. Exit status:
# that of install-boot.sh.
PATH=/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:$PATH
D=${FOLIO_DIR:-/mnt/onboard/.adds/folio}
OUT=${FOLIO_JOB_OUT:-/tmp/folio-run-once-install.out}

echo "=== run-once-install $(date)" > "$OUT"
sh "$D/boot/install-boot.sh" >> "$OUT" 2>&1
RC=$?
echo "=== install-boot.sh exited with $RC" >> "$OUT"
cat "$OUT" >> "$D/boot-install.log"
cat "$OUT"
rm -f "$OUT"
exit $RC
