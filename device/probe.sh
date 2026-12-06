#!/bin/sh
# Read-only hardware and boot-chain probe for the Kobo Clara BW (MediaTek MT8113, PLATFORM
# mt8113t-ntx). Collects the facts needed to decide how far the stock system can be replaced:
# partition layout, boot chain, signed-boot hints, recovery/factory-reset mechanism, kernel and
# drivers, userland tools.
#
# Usage: sh probe.sh [OUTDIR]        (default /mnt/onboard/.adds/folio/probe)
# Writes OUTDIR/probe-YYYYmmdd-HHMMSS/report.txt and raw/ (binary snippets), prints that
# directory as the last stdout line, exits 0 even when sections fail (non-zero only when OUTDIR
# cannot be created or has under 64 MiB free). Progress goes to stderr.
#
# It must be incapable of changing the device:
#   - every redirection targets the output directory (or /dev/null);
#   - block devices are only ever read: dd if=<dev> of=<file under OUT> with explicit counts;
#   - every command that reaches the report goes through run()/exec_cmd(), which accept only a
#     fixed allowlist (allowed()) with per-command argument checks, never abort the probe and
#     record the command line, its output and its exit status;
#   - nothing is mounted, loaded, killed, formatted or written into /sys or /proc.
# Privacy: no wpa_supplicant.conf content (existence, size and network= count only), no Kobo
# database, salt, certificates or .kobo/Kobo/; the serial number and the last three MAC octets
# are masked in the report. Binary dumps in raw/ are copies and cannot be masked.
#
# Testing: every absolute system path read is prefixed with ${PROBE_ROOT:-} (empty in
# production) and the block-device base is ${PROBE_DEV:-/dev}.
#
# Facts and guesses:
#   - the HW CONFIG sector (512-byte sector 1024 of mmcblk0) and the exact ntx_hwconfig read
#     form `-s -p /dev/mmcblk0 FIELD` come from KOReader's koreader.sh (platform detection).
#     That script has no list form of ntx_hwconfig, so only CPU and PCB are asked.
#   - /mnt/onboard/.kobo/version is a comma-separated line whose first field is the serial
#     (spec of this probe); the meaning of the other fields is not assumed.
#   - GUESS: MediaTek boot magics (MMM, BRLYT, EMMC_BOOT, BFBF) are looked for at offsets 0 and
#     0x200 only; their real offsets on this platform are not known.
#   - GUESS: busybox on the device has od (or hexdump) with -j/-N (-s/-n), find -maxdepth,
#     grep -I, head -c, tail -c and df -P -k. Missing tools show up as failed commands.
PATH=$PATH:/sbin:/bin:/usr/sbin:/usr/bin

R=${PROBE_ROOT:-}
D=${PROBE_DEV:-/dev}
OUTBASE=${1:-$R/mnt/onboard/.adds/folio/probe}
MIN_FREE_KB=65536

log() { echo "probe: $*" >&2; }

# ---- output directory and free-space guard -------------------------------------------------
mkdir -p "$OUTBASE" 2>/dev/null || { log "cannot create $OUTBASE"; exit 1; }
free_kb=$(df -P -k "$OUTBASE" 2>/dev/null | tail -n 1 | { read -r _a _b _c avail _rest; echo "$avail"; })
case $free_kb in
    ''|*[!0-9]*) log "GUESS: cannot read free space of $OUTBASE, continuing" ;;
    *) if [ "$free_kb" -lt "$MIN_FREE_KB" ]; then
           log "only $free_kb KiB free on $OUTBASE, need $MIN_FREE_KB: refusing to start"
           exit 3
       fi ;;
esac
OUT=$OUTBASE/probe-$(date +%Y%m%d-%H%M%S)
mkdir -p "$OUT/raw" 2>/dev/null || { log "cannot create $OUT"; exit 1; }
REPORT=$OUT/report.txt
RAW=$OUT/raw
TMP=$OUT/.tmp1
TMP2=$OUT/.tmp2
LIST=$OUT/.list
PARTS=$OUT/.parts
TABLE=$OUT/.table
SBM=$OUT/.sbmatch
BBL=$OUT/.bblist
: > "$REPORT" || { log "cannot write $REPORT"; exit 1; }

CUR=
FAILED=
CAP=0
rc=0
MAGICS=
SERIAL=
MACSED='s/\([0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]\):[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]/\1:xx:xx:xx/g'

# The serial is the first comma-separated field of .kobo/version; learn it first so that every
# later line of output can be masked.
VERSION_FILE=$R/mnt/onboard/.kobo/version
if [ -r "$VERSION_FILE" ]; then
    IFS= read -r _vline < "$VERSION_FILE"
    SERIAL=${_vline%%,*}
    case $SERIAL in ''|*[!A-Za-z0-9]*) SERIAL= ;; esac
fi

say() { printf '%s\n' "$*" >> "$REPORT"; }

# mask FILE: print FILE with the serial and the last three MAC octets masked.
mask() {
    if [ -n "$SERIAL" ]; then
        sed -e "$MACSED" -e 's/serialno=[^ ]*/serialno=<serial>/g' -e "s/$SERIAL/<serial>/g" "$1"
    else
        sed -e "$MACSED" -e 's/serialno=[^ ]*/serialno=<serial>/g' "$1"
    fi
}

sect() {
    CUR=$1
    say ""
    say "==== $1 ===="
    log "section $1"
}

mark_fail() {
    case " $FAILED " in
        *" $CUR "*) ;;
        *) FAILED="$FAILED $CUR" ;;
    esac
}

# allowed CMD ARGS...: the fixed allowlist, with argument checks for commands that could do
# more than read. Returns non-zero for anything else.
allowed() {
    _c=$1
    shift
    case $_c in
        cat|ls|grep|head|tail|wc|readlink|uname|id|df|ps|hexdump|od|sha256sum|md5sum|tr|sort|cut)
            return 0 ;;
        sed)
            for _a in "$@"; do
                case $_a in -i*|--in-place*) return 1 ;; esac
            done
            return 0 ;;
        date)
            [ $# -eq 0 ] && return 0
            [ $# -eq 1 ] && case $1 in +*) return 0 ;; esac
            return 1 ;;
        dd)
            _cnt=0
            for _a in "$@"; do
                case $_a in
                    count=*) _cnt=1 ;;
                    of=*) case $_a in "of=$RAW/"*|"of=$OUT/"*) ;; *) return 1 ;; esac ;;
                esac
            done
            [ "$_cnt" = 1 ] ;;
        find)
            _md=0
            for _a in "$@"; do
                case $_a in
                    -exec|-execdir|-ok|-okdir|-delete|-fprint*|-fls) return 1 ;;
                    -maxdepth) _md=1 ;;
                esac
            done
            [ "$_md" = 1 ] ;;
        dmesg|fw_printenv|blkid) [ $# -eq 0 ] ;;
        ifconfig) [ $# -eq 0 ] || { [ $# -eq 1 ] && [ "$1" = -a ]; } ;;
        busybox) [ $# -eq 0 ] || { [ $# -eq 1 ] && [ "$1" = --list ]; } ;;
        hwclock) [ $# -eq 1 ] && [ "$1" = -r ] ;;
        fdisk) [ $# -eq 1 ] && [ "$1" = -l ] ;;
        ntx_hwconfig)
            # exactly KOReader's read form: ntx_hwconfig -s -p /dev/mmcblk0 FIELD
            [ $# -eq 4 ] && [ "$1" = -s ] && [ "$2" = -p ] && [ "$3" = "$D/mmcblk0" ] || return 1
            case $4 in CPU|PCB) return 0 ;; esac
            return 1 ;;
        *) return 1 ;;
    esac
}

# exec_cmd CMD ARGS...: run one command, output into $TMP, status into $rc. Tolerates a missing
# tool, never aborts. A failure (other than grep finding nothing) marks the current section.
exec_cmd() {
    if ! allowed "$@"; then
        echo "[refused: not on the allowlist]" > "$TMP"
        rc=126
    elif ! command -v "$1" > /dev/null 2>&1; then
        echo "[not found: $1]" > "$TMP"
        rc=127
    else
        "$@" < /dev/null > "$TMP" 2>&1
        rc=$?
    fi
    if [ "$rc" -ne 0 ]; then
        if [ "$1" = grep ] && [ "$rc" -eq 1 ]; then :; else mark_fail; fi
    fi
}

# emit: append $TMP (masked, capped to $CAP lines when CAP > 0) to the report.
emit() {
    mask "$TMP" > "$TMP2"
    _n=$(wc -l < "$TMP2")
    _n=$((_n + 0))
    if [ "$CAP" -gt 0 ] && [ "$_n" -gt "$CAP" ]; then
        head -n "$CAP" "$TMP2" >> "$REPORT"
        say "[... capped at $CAP of $_n lines]"
    else
        cat "$TMP2" >> "$REPORT"
        if [ -s "$TMP2" ] && [ -n "$(tail -c 1 "$TMP2")" ]; then printf '\n' >> "$REPORT"; fi
    fi
}

# run CMD ARGS...: echo the command line, its output and its exit status into the report.
run() {
    say "\$ $*"
    exec_cmd "$@"
    emit
    say "[exit $rc]"
}

# runc N CMD ARGS...: like run, output capped at N lines.
runc() {
    CAP=$1
    shift
    run "$@"
    CAP=0
}

# kv LABEL FILE: one-line value of a small sysfs/proc file (a builtin read, no command).
kv() {
    if [ -r "$2" ]; then
        _v=
        IFS= read -r _v < "$2"
        say "$1: $_v"
    else
        say "$1: (absent or unreadable: ${2#"$R"})"
    fi
}

present() { # LABEL PATH
    if [ -e "$2" ]; then say "$1: present"; else say "$1: absent"; fi
}

# hexd FILE N: hex dump of the first N bytes (hexdump -C, else od).
hexd() {
    if command -v hexdump > /dev/null 2>&1; then
        run hexdump -C -n "$2" "$1"
    else
        run od -A x -t x1 -N "$2" "$1"
    fi
}

# hexat FILE OFFSET LEN: lowercase hex of LEN bytes at OFFSET, no spaces (reads copies in raw/).
hexat() {
    _h=$(od -A n -t x1 -j "$2" -N "$3" "$1" 2> /dev/null | tr -d ' \n')
    if [ -z "$_h" ] && command -v hexdump > /dev/null 2>&1; then
        _h=$(hexdump -s "$2" -n "$3" -e '1/1 "%02x"' "$1" 2> /dev/null)
    fi
    printf '%s' "$_h"
}

# mchk FILE OFFSET HEX NAME: add NAME to $MAGICS when the bytes at OFFSET equal HEX.
mchk() {
    case " $MAGICS " in *" $4 "*) return 0 ;; esac
    _len=$((${#3} / 2))
    if [ "$(hexat "$1" "$2" "$_len")" = "$3" ]; then MAGICS="$MAGICS${MAGICS:+ }$4"; fi
}

# detect_magic FILE: set $MAGICS to the recognised magics of a dumped header.
detect_magic() {
    MAGICS=
    _f=$1
    mchk "$_f" 0 414e44524f494421 ANDROID!
    mchk "$_f" 0 d00dfeed FIT/DTB
    mchk "$_f" 0 27051956 uImage
    mchk "$_f" 0 1f8b gzip
    mchk "$_f" 0 68737173 squashfs
    mchk "$_f" 1080 53ef ext
    mchk "$_f" 0 55424923 UBI
    mchk "$_f" 0 4546492050415254 GPT
    mchk "$_f" 512 4546492050415254 GPT
    mchk "$_f" 54 464154 FAT
    mchk "$_f" 82 4641543332 FAT32
    # GUESS: MediaTek boot header magics at offset 0 or 0x200 (real offsets unknown).
    for _o in 0 512; do
        mchk "$_f" "$_o" 454d4d435f424f4f54 EMMC_BOOT
        mchk "$_f" "$_o" 42524c5954 BRLYT
        mchk "$_f" "$_o" 42464246 BFBF
        mchk "$_f" "$_o" 4d4d4d MMM
    done
}

# dump_raw LABEL SOURCE: read the first 64 KiB of SOURCE into raw/LABEL.bin and summarise it.
# Sets $MAGICS for the caller.
dump_raw() {
    _dest=$RAW/$1.bin
    say ""
    say "--- $1 ($2) ---"
    run dd if="$2" of="$_dest" bs=4096 count=16
    MAGICS=
    if [ -s "$_dest" ]; then
        _sz=$(wc -c < "$_dest")
        say "size: $((_sz + 0)) bytes"
        run sha256sum "$_dest"
        hexd "$_dest" 64
        detect_magic "$_dest"
        say "magic: ${MAGICS:-none}"
    else
        rm -f "$_dest"
        say "(nothing read)"
        mark_fail
    fi
}

# mib SECTORS: sectors of 512 bytes as MiB with two decimals.
mib() {
    _s=$(($1 + 0))
    _fr=$(((_s % 2048) * 100 / 2048)); [ "$_fr" -lt 10 ] && _fr=0$_fr; echo "$((_s / 2048)).$_fr"
}

# print_prop FILE: a device-tree property, text as text, anything else as a hex dump, <= 4 KiB.
print_prop() {
    _p=$1
    if [ ! -f "$_p" ]; then
        say "\$ ${_p#"$R"}"
        say "(absent)"
        mark_fail
        return
    fi
    _left=$(tr -d '[:print:]\000\n\t' < "$_p" 2> /dev/null | head -c 1)
    _sz=$(wc -c < "$_p")
    if [ -z "$_left" ]; then
        say "\$ ${_p#"$R"} (text, $((_sz + 0)) bytes)"
        head -c 4096 "$_p" 2> /dev/null | tr '\000' ' ' >> "$REPORT"
        printf '\n' >> "$REPORT"
    else
        say "\$ ${_p#"$R"} (binary, $((_sz + 0)) bytes, first 4096 shown)"
        if command -v hexdump > /dev/null 2>&1; then
            run hexdump -C -n 4096 "$_p"
        else
            run od -A x -t x1 -N 4096 "$_p"
        fi
    fi
}

# is_text FILE: true when FILE has no binary content.
is_text() { grep -qI . "$1" 2> /dev/null; }

say "folio probe, read-only. PROBE_ROOT='$R' PROBE_DEV='$D'"
say "output: $OUT"

# ======================================================================================
sect identity
run date
run hwclock -r
run cat "$R/proc/uptime"
run uname -a
run cat "$R/proc/version"
run cat "$R/proc/cpuinfo"
runc 8 cat "$R/proc/meminfo"
run id
say "\$ ${VERSION_FILE#"$R"} (serial masked)"
if [ -r "$VERSION_FILE" ]; then
    IFS= read -r _vline < "$VERSION_FILE"
    _rest=$_vline
    _i=1
    say "line: <serial>${_vline#"$SERIAL"}"
    while :; do
        case $_rest in
            *,*) _field=${_rest%%,*}; _rest=${_rest#*,} ;;
            *) _field=$_rest; _rest= ;;
        esac
        if [ "$_i" -eq 1 ]; then say "field 1: <serial>"; else say "field $_i: $_field"; fi
        [ -z "$_rest" ] && break
        _i=$((_i + 1))
    done
else
    say "(absent or unreadable)"
    mark_fail
fi
say "\$ environment (only PLATFORM PRODUCT WIFI_MODULE INTERFACE PATH LD_LIBRARY_PATH NICKEL_HOME)"
for _var in PLATFORM PRODUCT WIFI_MODULE INTERFACE PATH LD_LIBRARY_PATH NICKEL_HOME; do
    eval "_set=\${$_var+set}"
    if [ -n "$_set" ]; then
        eval "_val=\$$_var"
        say "$_var=$_val"
    else
        say "$_var=(unset)"
    fi
done
run cat "$R/proc/1/comm"
run readlink "$R/sbin/init"
run ls -l "$R/sbin/init"

# ======================================================================================
sect boot-arguments
run cat "$R/proc/cmdline"
print_prop "$R/proc/device-tree/model"
print_prop "$R/proc/device-tree/compatible"
say "\$ everything under /proc/device-tree/chosen"
if [ -d "$R/proc/device-tree/chosen" ]; then
    exec_cmd find "$R/proc/device-tree/chosen" -maxdepth 3 -type f
    sort "$TMP" > "$LIST"
    if [ -s "$LIST" ]; then
        while IFS= read -r _f; do
            print_prop "$_f"
        done < "$LIST"
    else
        say "(no properties)"
    fi
else
    say "(absent)"
    mark_fail
fi

# ======================================================================================
sect storage-layout
run cat "$R/proc/partitions"
run cat "$R/proc/mounts"
run cat "$R/proc/mtd"
run df
: > "$PARTS"
for _b in "$R"/sys/block/mmcblk*; do
    [ -e "$_b" ] || continue
    _bn=${_b##*/}
    case $_bn in *boot[0-9]*|*rpmb*) continue ;; esac
    say ""
    say "--- /sys/block/$_bn ---"
    kv "$_bn size (512-byte sectors)" "$_b/size"
    kv "$_bn ro" "$_b/ro"
    for _p in "$_b"/"$_bn"p*; do
        [ -d "$_p" ] || continue
        _pn=${_p##*/}
        say "$_pn:"
        kv "  size (sectors)" "$_p/size"
        kv "  start (sector)" "$_p/start"
        run grep -E '^(PARTNAME|DEVNAME)=' "$_p/uevent"
        _pname=
        if [ -r "$_p/uevent" ]; then
            while IFS= read -r _l; do
                case $_l in PARTNAME=*) _pname=${_l#PARTNAME=} ;; esac
            done < "$_p/uevent"
        fi
        _psz=; _pst=
        [ -r "$_p/size" ] && IFS= read -r _psz < "$_p/size"
        [ -r "$_p/start" ] && IFS= read -r _pst < "$_p/start"
        printf '%s|%s|%s|%s\n' "$_pn" "${_pname:-$_pn}" "${_pst:-0}" "${_psz:-0}" >> "$PARTS"
    done
done
say ""
say "--- boot partitions and rpmb (presence and sysfs attributes only; rpmb is never read) ---"
for _n in mmcblk0boot0 mmcblk0boot1 mmcblk0rpmb; do
    if [ -e "$R/sys/block/$_n" ] || [ -e "$D/$_n" ]; then
        say "$_n: present"
        kv "  size (sectors)" "$R/sys/block/$_n/size"
        kv "  ro" "$R/sys/block/$_n/ro"
        kv "  force_ro" "$R/sys/block/$_n/force_ro"
    else
        say "$_n: absent"
    fi
done
for _d in "$D/block/by-name" "$D/disk/by-partlabel" "$D"/block/platform/*/by-name; do
    if [ -d "$_d" ]; then
        run ls -l "$_d"
    else
        say "\$ ls -l ${_d#"$R"}: (absent)"
    fi
done
if command -v fdisk > /dev/null 2>&1; then run fdisk -l; else say "fdisk: not present"; fi
if command -v blkid > /dev/null 2>&1; then run blkid; else say "blkid: not present"; fi

# ======================================================================================
sect raw-headers
say "First 64 KiB (dd bs=4096 count=16) of the disk, both boot partitions and every partition."
say "rpmb is skipped. Copies are in raw/."
: > "$TABLE"
dump_raw mmcblk0 "$D/mmcblk0"
DISK_MAGICS=$MAGICS
dump_raw mmcblk0boot0 "$D/mmcblk0boot0"
dump_raw mmcblk0boot1 "$D/mmcblk0boot1"
while IFS='|' read -r _pn _pname _pst _psz; do
    [ -n "$_pn" ] || continue
    dump_raw "$_pn" "$D/$_pn"
    printf '%s|%s|%s|%s|%s\n' "$_pname" "$_pst" "$(mib "$_psz")" "$(echo "${MAGICS:--}" | tr ' ' '+')" "$_pn" >> "$TABLE"
done < "$PARTS"

# ======================================================================================
sect signed-boot-and-recovery
exec_cmd dmesg
mask "$TMP" | head -c 8388608 > "$RAW/dmesg.txt"
say "\$ dmesg > raw/dmesg.txt  [exit $rc, $(wc -c < "$RAW/dmesg.txt" | tr -d ' ') bytes, masked]"
HINTS='secure|verif|sbc|efuse|avb|dm-verity|lk |preloader|tee|recovery|bootloader|boot reason|boot mode|wdt|reset'
say "\$ grep -i -E '$HINTS' raw/dmesg.txt"
grep -i -E "$HINTS" "$RAW/dmesg.txt" > "$SBM" 2> /dev/null
CAP=300
cp_n=$(wc -l < "$SBM")
head -n 300 "$SBM" >> "$REPORT"
if [ "$((cp_n + 0))" -gt 300 ]; then say "[... capped at 300 of $((cp_n + 0)) lines]"; fi
CAP=0
if command -v fw_printenv > /dev/null 2>&1; then run fw_printenv; else say "fw_printenv: not present"; fi
if [ -e "$R/etc/fw_env.config" ]; then run cat "$R/etc/fw_env.config"; else say "/etc/fw_env.config: absent"; fi
say "\$ HW CONFIG sector, as KOReader's koreader.sh reads it (512-byte sector 1024 of mmcblk0)"
run dd if="$D/mmcblk0" of="$RAW/hwconfig-sector.bin" bs=512 skip=1024 count=1
if [ -s "$RAW/hwconfig-sector.bin" ]; then
    run grep -c "HW CONFIG" "$RAW/hwconfig-sector.bin"
    hexd "$RAW/hwconfig-sector.bin" 128
else
    rm -f "$RAW/hwconfig-sector.bin"
fi
run ntx_hwconfig -s -p "$D/mmcblk0" CPU
run ntx_hwconfig -s -p "$D/mmcblk0" PCB
if [ -f "$R/bin/kobo_config.sh" ] && is_text "$R/bin/kobo_config.sh"; then
    run cat "$R/bin/kobo_config.sh"
else
    say "/bin/kobo_config.sh: absent or not a text script"
fi

# ======================================================================================
sect startup-and-reset-scripts
run cat "$R/etc/inittab"
run ls -l "$R/etc/init.d"
for _s in "$R/etc/init.d/rcS" "$R"/etc/init.d/*; do
    [ -f "$_s" ] || continue
    case $_s in "$R/etc/init.d/rcS") [ "$_s" = "$_SEEN_RCS" ] && continue; _SEEN_RCS=$_s ;; esac
    _sz=$(wc -c < "$_s")
    if [ "$((_sz + 0))" -gt 65536 ]; then
        say "--- ${_s#"$R"}: $((_sz + 0)) bytes, over 64 KiB, skipped ---"
    elif is_text "$_s"; then
        say "--- ${_s#"$R"} ---"
        run cat "$_s"
    else
        say "--- ${_s#"$R"}: not text, skipped ---"
    fi
done
runc 400 ls -lR "$R/usr/local/Kobo"
KEYWORDS='recovery|factory|KoboRoot|upgrade|restore'
say "\$ text files (<256 KiB, maxdepth 2) under /etc /sbin /bin /usr/local/Kobo matching '$KEYWORDS' (names and up to 5 lines each, capped at 300 lines)"
: > "$LIST"
for _d in "$R/etc" "$R/sbin" "$R/bin" "$R/usr/local/Kobo"; do
    [ -d "$_d" ] || continue
    exec_cmd find "$_d" -maxdepth 2 -type f -size -256k
    cat "$TMP" >> "$LIST"
done
: > "$TMP2"
while IFS= read -r _f; do
    [ -f "$_f" ] || continue
    exec_cmd grep -I -n -i -E "$KEYWORDS" "$_f"
    if [ "$rc" -eq 0 ]; then
        printf '%s\n' "--- ${_f#"$R"}" >> "$TMP2"
        head -n 5 "$TMP" >> "$TMP2"
    fi
done < "$LIST"
mask "$TMP2" > "$TMP"
CAP=300
emit
CAP=0

# ======================================================================================
sect kernel-and-drivers
run cat "$R/proc/modules"
say "\$ find /drivers -name '*.ko' (size in bytes, then path)"
exec_cmd find "$R/drivers" -maxdepth 4 -name '*.ko'
if [ "$rc" -eq 0 ]; then
    sort "$TMP" > "$LIST"
    while IFS= read -r _f; do
        _sz=$(wc -c < "$_f")
        printf '%s %s\n' "$((_sz + 0))" "${_f#"$R"}" >> "$REPORT"
    done < "$LIST"
else
    emit
fi
say "[exit $rc]"
runc 200 ls -lR "$R/lib/firmware"
run dd if="$R/proc/config.gz" of="$RAW/config.gz" bs=4096 count=64
if [ ! -s "$RAW/config.gz" ]; then rm -f "$RAW/config.gz"; fi
run cat "$R/proc/bus/input/devices"
for _a in name modes virtual_size bits_per_pixel stride; do
    kv "fb0/$_a" "$R/sys/class/graphics/fb0/$_a"
done
for _d in power_supply backlight leds rtc; do
    if [ -d "$R/sys/class/$_d" ]; then run ls -l "$R/sys/class/$_d"; else say "/sys/class/$_d: absent"; fi
done
present /dev/wmtWifi "$D/wmtWifi"
present /proc/driver/wmt_dbg "$R/proc/driver/wmt_dbg"
present /dev/ntx_io "$D/ntx_io"
present /sys/power/state "$R/sys/power/state"
present /sys/power/state-extended "$R/sys/power/state-extended"
if [ -d "$R/sys/class/udc" ]; then run ls -l "$R/sys/class/udc"; else say "/sys/class/udc: absent"; fi

# ======================================================================================
sect userland
run busybox --list
if [ "$rc" -eq 0 ]; then
    cat "$TMP" > "$BBL"
else
    : > "$BBL"
    run busybox
fi
say "\$ tools on PATH (path, and whether it is a busybox applet)"
for _t in dd fdisk sfdisk parted sgdisk mkfs.ext4 mkfs.vfat fsck.vfat dosfsck e2fsck \
    resize2fs losetup kexec flash_erase nandwrite fw_printenv fw_setenv wpa_supplicant \
    wpa_cli dhcpcd udhcpc ntpd ntpdate rdate dropbear sshd telnetd tar gzip xz zstd \
    unsquashfs pivot_root switch_root chroot reboot poweroff; do
    _path=$(command -v "$_t" 2> /dev/null)
    if [ -z "$_path" ]; then
        say "$_t: not found"
    elif grep -qx "$_t" "$BBL" 2> /dev/null; then
        say "$_t: $_path (busybox applet)"
    else
        say "$_t: $_path"
    fi
done
run ls -l "$R"/lib/libc* "$R"/lib/ld-*
say "\$ rootfs mount line"
_root_line=
if [ -r "$R/proc/mounts" ]; then
    while IFS= read -r _l; do
        case $_l in *" / "*) _root_line=$_l ;; esac
    done < "$R/proc/mounts"
fi
if [ -n "$_root_line" ]; then
    say "$_root_line"
    case ",$(echo "$_root_line" | cut -d ' ' -f 4)," in
        *,rw,*) say "rootfs is read-write" ;;
        *,ro,*) say "rootfs is read-only" ;;
        *) say "rootfs: cannot tell" ;;
    esac
else
    say "(no ' / ' line in /proc/mounts)"
    mark_fail
fi
run ps

# ======================================================================================
sect network
run ifconfig -a
if [ -d "$R/sys/class/net" ]; then run ls "$R/sys/class/net"; else say "/sys/class/net: absent"; mark_fail; fi
for _f in "$R/etc/wpa_supplicant/wpa_supplicant.conf" "$R/mnt/onboard/.kobo/wpa_supplicant.conf"; do
    if [ -f "$_f" ]; then
        say "${_f#"$R"}: present (content deliberately not read)"
        run wc -c "$_f"
        run grep -c 'network=' "$_f"
    else
        say "${_f#"$R"}: absent"
    fi
done
present /sbin/dhcpcd "$R/sbin/dhcpcd"
present /etc/udhcpc.d/default.script "$R/etc/udhcpc.d/default.script"

# ======================================================================================
sect summary
say "partition table (name, start sector, size MiB, magic):"
say "$(printf '%-18s %10s %9s  %s' name start 'size(MiB)' magic)"
if [ -s "$TABLE" ]; then
    while IFS='|' read -r _n _st _mb _mg _dev; do
        say "$(printf '%-18s %10s %9s  %s  (%s)' "$_n" "$_st" "$_mb" "$_mg" "$_dev")"
    done < "$TABLE"
else
    say "(no partitions found)"
fi
_dsz=
[ -r "$R/sys/block/mmcblk0/size" ] && IFS= read -r _dsz < "$R/sys/block/mmcblk0/size"
if [ -n "$_dsz" ]; then
    say "total disk size: $(mib "$_dsz") MiB ($_dsz sectors)"
else
    say "total disk size: unknown"
fi
say "disk header magic: ${DISK_MAGICS:-none}"
_kv=
[ -r "$R/proc/version" ] && IFS= read -r _kv < "$R/proc/version"
say "kernel: ${_kv:-unknown}"
if [ -s "$SBM" ]; then
    _nsb=$(wc -l < "$SBM")
    say "signed-boot keywords in dmesg: YES, $((_nsb + 0)) matching lines (first 80):"
    head -n 80 "$SBM" >> "$REPORT"
else
    say "signed-boot keywords in dmesg: no match"
fi
say "sections with at least one failed command:${FAILED:- none}"

rm -f "$TMP" "$TMP2" "$LIST" "$PARTS" "$TABLE" "$SBM" "$BBL"
log "done: $OUT"
echo "$OUT"
exit 0
