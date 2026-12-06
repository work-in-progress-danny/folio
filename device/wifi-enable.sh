#!/bin/sh
# Power the Wi-Fi radio on, join a saved network and print this device's IPv4 address.
#
# Run by Folio as `sh wifi-enable.sh` (cwd /, stdin null) while Nickel is NOT running.
# Contract: exit 0 and the last non-empty stdout line is the IPv4 address; nothing else goes
# to stdout. On failure it powers Wi-Fi off again, exits non-zero, and the last stderr line is
# `FAILED: <plain sentence>` (Folio shows the last few stderr lines). Idempotent: if the
# interface already has an address and wpa_supplicant reports COMPLETED, it only prints it.
#
# Saved networks come from Kobo's software: the network must have been joined there once.
# There is no network picker or password entry in Folio.
#
# Facts: the power-on sequence is the wlan_drv_gen4m / "wmt" branch of KOReader's
# enable-wifi.sh (modules from /drivers/$PLATFORM/mt66xx loaded only if absent from
# /proc/modules, 250 ms after each, the wmt_dbg sequence, `echo 1 > /dev/wmtWifi`, 250 ms).
# Config file choice and wpa_supplicant arguments: KOReader's enable-wifi.sh (-D nl80211;
# `-s` only with the /etc config, "not supported in FW 5.x"). Waiting for the interface and
# `env -u LD_LIBRARY_PATH`: Plato's wifi-enable.sh. dhcpcd arguments: KOReader's obtain-ip.sh.
# The udhcpc fallback is Plato's, made synchronous (-n instead of -b).
# The environment variables below default to production values; tests override them.
PATH=$PATH:/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib
NET_SYS=${NET_SYS:-/sys/class/net}
WMT_DEV=${WMT_DEV:-/dev/wmtWifi}
WMT_DBG=${WMT_DBG:-/proc/driver/wmt_dbg}
PROC_MODULES=${PROC_MODULES:-/proc/modules}
DHCPCD=${DHCPCD:-/sbin/dhcpcd}
WPA_CONF_KOBO=${WPA_CONF_KOBO:-/mnt/onboard/.kobo/wpa_supplicant.conf}
WPA_CONF_ETC=${WPA_CONF_ETC:-/etc/wpa_supplicant/wpa_supplicant.conf}

log() { echo "wifi-enable.sh: $*" >&2; }

PLATFORM=${PLATFORM:-mt8113t-ntx}
WIFI_MODULE=${WIFI_MODULE:-wlan_drv_gen4m}
KMOD_PATH=${KMOD_PATH:-/drivers/$PLATFORM/mt66xx}
# wlan0 on this device (firmware 4.46: rcS sets INTERFACE=wlan0 for the MT8113T radio).
# Corrected below if it is not there.
INTERFACE=${INTERFACE:-wlan0}
if [ "$PLATFORM" != mt8113t-ntx ] || [ "$WIFI_MODULE" != wlan_drv_gen4m ]; then
    log "unsupported platform '$PLATFORM' / module '$WIFI_MODULE' (only mt8113t-ntx / wlan_drv_gen4m)"
    exit 2
fi

# Use $INTERFACE if it exists, else the only wireless interface. Returns 1 if there is none.
find_if() {
    [ -e "$NET_SYS/$INTERFACE" ] && return 0
    n=0
    found=
    for d in "$NET_SYS"/*; do
        [ -e "$d/wireless" ] || [ -e "$d/phy80211" ] || continue
        n=$((n + 1))
        found=${d##*/}
    done
    if [ "$n" -eq 1 ]; then
        log "interface $INTERFACE not found, using $found"
        INTERFACE=$found
        return 0
    fi
    return 1
}

# The power-off steps, the same as wifi-disable.sh (duplicated, as usb-enable.sh and
# usb-disable.sh duplicate teardown). Every step tolerates "already off".
power_off() {
    if find_if; then
        if [ -x "$DHCPCD" ]; then
            log "dhcpcd -k $INTERFACE"
            "$DHCPCD" -d -k "$INTERFACE" >&2 2>&1
        fi
        killall -q -TERM udhcpc default.script >&2 2>&1
        log "wpa_cli terminate, $INTERFACE down"
        wpa_cli -i "$INTERFACE" terminate >&2 2>&1
        ifconfig "$INTERFACE" down >&2 2>&1
    else
        killall -q -TERM udhcpc default.script >&2 2>&1
    fi
    usleep 200000
    if [ -e "$WMT_DEV" ]; then
        if echo 0 > "$WMT_DEV" 2> /dev/null; then
            log "powered off ($WMT_DEV <- 0)"
        else
            log "cannot write 0 to $WMT_DEV"
            return 1
        fi
    fi
    return 0
}

# Power Wi-Fi off, then fail with a sentence for the user. The FAILED line is the last line.
die() {
    log "failing, powering Wi-Fi off"
    power_off
    log "FAILED: $*"
    exit 1
}

# Print the IPv4 address of $INTERFACE, or nothing. Parses busybox `ifconfig` ("inet addr:"),
# net-tools style `ifconfig` ("inet A.B.C.D") and, if there is an `ip`, `ip -4 addr show`.
get_addr() {
    a=$(ifconfig "$INTERFACE" 2> /dev/null | sed -n -e 's/.*inet addr:\([0-9][0-9.]*\).*/\1/p' -e 's/^[ 	]*inet \([0-9][0-9.]*\)[ /].*/\1/p' | head -n 1)
    if [ -z "$a" ] && command -v ip > /dev/null 2>&1; then
        a=$(ip -4 addr show "$INTERFACE" 2> /dev/null | sed -n 's/^[ 	]*inet \([0-9][0-9.]*\).*/\1/p' | head -n 1)
    fi
    [ "$a" = 0.0.0.0 ] && a=
    echo "$a"
}

is_associated() {
    wpa_cli -i "$INTERFACE" status 2> /dev/null | grep -q 'wpa_state=COMPLETED'
}

# Load a kernel module unless it is already loaded (KOReader's insmod_asneeded).
insmod_asneeded() {
    grep -q "^$1 " "$PROC_MODULES" 2> /dev/null && return 0
    log "insmod $1"
    insmod "$KMOD_PATH/$1.ko" >&2 2>&1 || log "insmod $1 failed"
    usleep 250000
}

wmt_dbg() {
    echo "$1" > "$WMT_DBG" 2> /dev/null || log "cannot write '$1' to $WMT_DBG"
}

# Run a command without Kobo's LD_LIBRARY_PATH, as Plato does for wpa_supplicant.
run_clean() {
    if [ -n "$HAVE_ENV_U" ]; then
        env -u LD_LIBRARY_PATH "$@"
    else
        "$@"
    fi
}

log "start"

# Idempotent: already connected.
if find_if; then
    ADDR=$(get_addr)
    if [ -n "$ADDR" ] && is_associated; then
        log "already connected on $INTERFACE"
        echo "$ADDR"
        exit 0
    fi
fi

# Saved network: Kobo's config if present (no -s), else the /etc one with -s (KOReader).
if [ -f "$WPA_CONF_KOBO" ]; then
    CONF=$WPA_CONF_KOBO
    SFLAG=
else
    CONF=$WPA_CONF_ETC
    SFLAG=-s
fi
log "config $CONF"
# Firmware 4.46 ships /etc/wpa_supplicant/wpa_supplicant.conf (rcS creates it from a template).
# GUESS: that Kobo's software saves the networks there or in the .kobo copy.
if [ ! -f "$CONF" ] || ! grep -q '^[ 	]*network=' "$CONF"; then
    log "FAILED: No saved Wi-Fi network. Connect to Wi-Fi once in Kobo's software, then try again."
    exit 1
fi

# Power on (wmt branch of KOReader's enable-wifi.sh). Modules are loaded once, never unloaded.
insmod_asneeded wmt_drv
insmod_asneeded wmt_chrdev_wifi
insmod_asneeded wmt_cdev_bt
insmod_asneeded "$WIFI_MODULE"
# wmt_dbg_func_ctrl commands: enable debug commands, loopback test off, wait, on again.
wmt_dbg 0xDB9DB9
wmt_dbg "7 9 0"
sleep 1
wmt_dbg 0xDB9DB9
wmt_dbg "7 9 1"
# GUESS: the device node may need a moment after the modules load (KOReader just writes).
i=0
while [ ! -e "$WMT_DEV" ] && [ "$i" -lt 8 ]; do
    usleep 250000
    i=$((i + 1))
done
[ -e "$WMT_DEV" ] || die "Wi-Fi hardware did not start. Restart the device and try again."
echo 1 > "$WMT_DEV" 2> /dev/null || die "Wi-Fi hardware did not start. Restart the device and try again."
log "powered on ($WMT_DEV <- 1)"
usleep 250000

# Wait up to 4 s for the interface (Plato polls 20 x 0.2 s).
i=0
while ! find_if && [ "$i" -lt 16 ]; do
    usleep 250000
    i=$((i + 1))
done
find_if || die "Wi-Fi hardware did not start. Restart the device and try again."
log "interface $INTERFACE"
ifconfig "$INTERFACE" up >&2 2>&1

# wpa_supplicant, unless one is already running (KOReader: pkill -0).
if pkill -0 wpa_supplicant > /dev/null 2>&1; then
    log "wpa_supplicant already running"
else
    # Firmware 4.46 has busybox env. GUESS: that it supports -u (Plato uses it). Plain call if not.
    HAVE_ENV_U=
    env -u LD_LIBRARY_PATH true > /dev/null 2>&1 && HAVE_ENV_U=1
    log "wpa_supplicant -D nl80211 $SFLAG -i $INTERFACE -c $CONF"
    # SFLAG is empty or the single word -s, so it is left unquoted.
    # shellcheck disable=SC2086
    run_clean wpa_supplicant -D nl80211 $SFLAG -i "$INTERFACE" -c "$CONF" -C /var/run/wpa_supplicant -B >&2 2>&1 \
        || log "wpa_supplicant exited non-zero"
fi

# Wait up to 20 s for the association (KOReader waits 15 s).
i=0
while ! is_associated && [ "$i" -lt 80 ]; do
    usleep 250000
    i=$((i + 1))
done
is_associated || die "Could not join a saved Wi-Fi network. Check that the network is in range."
log "associated"

# Address. /sbin/dhcpcd exists on firmware 4.46; udhcpc otherwise.
if [ -x "$DHCPCD" ]; then
    log "dhcpcd -d -t 30 -w $INTERFACE"
    "$DHCPCD" -d -t 30 -w "$INTERFACE" >&2 2>&1 || log "dhcpcd exited non-zero"
else
    log "udhcpc on $INTERFACE"
    run_clean udhcpc -S -i "$INTERFACE" -s /etc/udhcpc.d/default.script -t 15 -T 2 -n -q >&2 2>&1 \
        || log "udhcpc exited non-zero"
fi
i=0
ADDR=$(get_addr)
while [ -z "$ADDR" ] && [ "$i" -lt 40 ]; do
    usleep 250000
    i=$((i + 1))
    ADDR=$(get_addr)
done
[ -n "$ADDR" ] || die "Joined the network but got no address."

SSID=$(wpa_cli -i "$INTERFACE" status 2> /dev/null | sed -n 's/^ssid=//p' | head -n 1)
[ -n "$SSID" ] && log "joined '$SSID'"
log "address $ADDR on $INTERFACE"
echo "$ADDR"
exit 0
