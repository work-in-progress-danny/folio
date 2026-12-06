#!/bin/sh
# Build the Folio root hook as a Kobo update tarball: target/hook/KoboRoot.tgz (plus
# target/hook/MANIFEST.txt). Kobo's start-up script unpacks .kobo/KoboRoot.tgz over / with
# `tar zxf ... -C /`, so the archive holds exactly three file entries and NO directory entries:
# a directory entry for ./etc or ./usr would reset the mode/owner of the device's existing
# directory, whereas busybox tar creates the missing /usr/local/folio by itself.
# The archive is written with Python's tarfile (plain ustar, root:root, fixed mtime, no pax
# headers or macOS metadata, gzip header without a timestamp), so it is reproducible and each
# property is under our control; it is then verified by listing it with tar and tarfile.
# Run on the Mac: sh tools/make-hook-tgz.sh
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
SRC=$HERE/../device/hook
OUT=$HERE/../target/hook
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
export COPYFILE_DISABLE=1
rm -f "$OUT/KoboRoot.tgz" "$OUT/MANIFEST.txt"

python3 -I - "$SRC" "$OUT" <<'PY'
import gzip, hashlib, io, sys, tarfile
src, out = sys.argv[1], sys.argv[2]
EPOCH = 1700000000
ENTRIES = [  # (archive path, source file, mode)
    ("./etc/udev/rules.d/97-folio.rules", "97-folio.rules", 0o644),
    ("./usr/local/folio/hook.sh", "hook.sh", 0o755),
    ("./usr/local/folio/hook-run.sh", "hook-run.sh", 0o755),
]
raw = io.BytesIO()
with tarfile.open(fileobj=raw, mode="w", format=tarfile.USTAR_FORMAT) as tf:
    for arc, name, mode in ENTRIES:
        data = open(src + "/" + name, "rb").read()
        ti = tarfile.TarInfo(arc)
        ti.size, ti.mode, ti.mtime = len(data), mode, EPOCH
        ti.uid = ti.gid = 0
        ti.uname = ti.gname = "root"
        ti.type = tarfile.REGTYPE
        tf.addfile(ti, io.BytesIO(data))
with open(out + "/KoboRoot.tgz", "wb") as f:
    with gzip.GzipFile(filename="", mode="wb", fileobj=f, mtime=0, compresslevel=9) as gz:
        gz.write(raw.getvalue())
PY

echo "tar tvzf:"
tar tvzf "$OUT/KoboRoot.tgz"
gunzip -t "$OUT/KoboRoot.tgz"

python3 -I - "$OUT" <<'PY'
import hashlib, os, sys, tarfile
out = sys.argv[1]
path = out + "/KoboRoot.tgz"
want = {
    "./etc/udev/rules.d/97-folio.rules": 0o644,
    "./usr/local/folio/hook.sh": 0o755,
    "./usr/local/folio/hook-run.sh": 0o755,
}
def fail(msg):
    sys.exit("make-hook-tgz.sh: VERIFY FAILED: " + msg)
size = os.path.getsize(path)
if size >= 16 * 1024:
    fail("archive is %d bytes (limit 16384)" % size)
lines = []
with tarfile.open(path, "r:gz") as tf:
    members = tf.getmembers()
    if len(members) != 3:
        fail("expected 3 entries, found %d" % len(members))
    if [m.name for m in members] != list(want):
        fail("entry names/order differ: %r" % [m.name for m in members])
    for m in members:
        if not m.isreg():
            fail("%s is not a regular file" % m.name)
        if m.mode != want[m.name]:
            fail("%s mode %o, want %o" % (m.name, m.mode, want[m.name]))
        if (m.uid, m.gid, m.uname, m.gname) != (0, 0, "root", "root"):
            fail("%s owner %s:%s (%s:%s)" % (m.name, m.uid, m.gid, m.uname, m.gname))
        if m.pax_headers or m.name.split("/")[-1].startswith("._"):
            fail("%s has pax headers or macOS metadata" % m.name)
        data = tf.extractfile(m).read()
        lines.append("%s mode=%04o owner=root:root size=%d sha256=%s" % (
            m.name, m.mode, len(data), hashlib.sha256(data).hexdigest()))
tar_sha = hashlib.sha256(open(path, "rb").read()).hexdigest()
lines.append("KoboRoot.tgz size=%d sha256=%s" % (size, tar_sha))
open(out + "/MANIFEST.txt", "w").write("\n".join(lines) + "\n")
PY
echo "OK: $OUT/KoboRoot.tgz"
echo "Install: copy it to .kobo/KoboRoot.tgz on the Kobo, eject; it applies and restarts itself."
