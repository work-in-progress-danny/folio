#!/bin/sh
# Power the Wi-Fi radio off (Wi-Fi transfer ends, or the launcher's safety net after Folio exits).
#
# Run by Folio and by folio.sh (from tmpfs). Idempotent: exit 0 when Wi-Fi is off afterwards,
# including when it was never on. Non-zero only if the power-off write itself failed.
# Logs every step to stderr.
#
# Why it matters: while the radio is powered, the MediaTek driver holds a kernel wake lock
# ("WLAN") that makes every suspend return at once, so the device cannot sleep.
#
# Facts: step order is KOReader's disable-wifi.sh (wlan_drv_gen4m branch: dhcpcd -k, kill
# udhcpc, wpa_cli terminate, ifconfig down, then `echo 0 > /dev/wmtWifi`, modules are never
# unloaded on this platform) plus Plato's wifi-disable.sh (killall udhcpc, 0.2 s sleep before
# the power write). KOReader's resolv.conf save/restore around the DHCP release is skipped:
# Folio never uses DNS and nothing here depends on /etc/resolv.conf.
# The environment variables below default to production values; tests override them.
PATH=$PATH:/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib
NET_SYS=${NET_SYS:-/sys/class/net}
WMT_DEV=${WMT_DEV:-/dev/wmtWifi}
DHCPCD=${DHCPCD:-/sbin/dhcpcd}

log() { echo "wifi-disable.sh: $*" >&2; }

PLATFORM=${PLATFORM:-mt8113t-ntx}
WIFI_MODULE=${WIFI_MODULE:-wlan_drv_gen4m}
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

# The power-off steps. Every step tolerates "already off". Duplicated in wifi-enable.sh (its
# die() needs the same steps), as usb-enable.sh and usb-disable.sh duplicate teardown.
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
        log "no wireless interface, skipping DHCP and wpa_supplicant shutdown"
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
    else
        log "$WMT_DEV does not exist, Wi-Fi was never powered"
    fi
    return 0
}

log "start"
if power_off; then
    exit 0
fi
log "FAILED: Could not switch Wi-Fi off."
exit 1
