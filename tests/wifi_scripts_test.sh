#!/bin/sh
# Host-side test of device/wifi-enable.sh and wifi-disable.sh. The scripts run unchanged; their
# overridable variables (NET_SYS, WMT_DEV, WMT_DBG, PROC_MODULES, KMOD_PATH, DHCPCD, WPA_CONF_*)
# point at a scratch directory and stub commands (insmod, ifconfig, wpa_cli, ...) come first on
# PATH, so nothing outside the scratch directory is touched and no root is needed. The stubs
# log every call to $W/stub.log with the content of the fake /dev/wmtWifi at that moment
# ("wmt=1" means the radio was on), and usleep/sleep return at once so the wait loops are fast.
# Run: sh tests/wifi_scripts_test.sh
HERE=$(cd "$(dirname "$0")" && pwd)
DEV=$HERE/../device
T=$(mktemp -d "${TMPDIR:-/tmp}/folio-wifi-test.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
FAILS=0
PASS=0

ok() { PASS=$((PASS + 1)); }
bad() { FAILS=$((FAILS + 1)); echo "  FAIL: $*"; }
check() { if "$@" > /dev/null 2>&1; then ok; else bad "$*"; fi; }
# has FILE PATTERN / lacks FILE PATTERN (fixed strings)
has() { if grep -qF -- "$2" "$1"; then ok; else bad "$1 should contain '$2'"; fi; }
lacks() { if grep -qF -- "$2" "$1"; then bad "$1 should not contain '$2'"; else ok; fi; }
# line number of the first line containing a fixed string, 0 if none
lineno() { grep -nF -- "$2" "$1" | head -n 1 | cut -d: -f1 | grep . || echo 0; }
# before FILE A B: A appears, and B appears after it
before() {
    a=$(lineno "$1" "$2")
    b=$(lineno "$1" "$3")
    if [ "$a" -gt 0 ] && [ "$b" -gt "$a" ]; then ok; else bad "$1: '$2' (line $a) should come before '$3' (line $b)"; fi
}
eq() { if [ "$1" = "$2" ]; then ok; else bad "$3: expected '$2', got '$1'"; fi; }

# Stub commands, shared by all cases. Behaviour is driven by files in $W (set by the case):
#   can_assoc  wpa_supplicant makes wpa_cli report COMPLETED   lease  dhcpcd/udhcpc give an address
#   no_dhcpcd  (case setting) DHCPCD points at a missing file   STUB_IF  interface name the driver creates
BIN=$T/bin
mkdir -p "$BIN"
mkstub() { # NAME BODY
    {
        echo '#!/bin/sh'
        echo 'echo "$(basename "$0") $* [wmt=$(cat "$WMT_DEV" 2>/dev/null)]" >> "$W/stub.log"'
        echo "$2"
    } > "$BIN/$1"
    chmod 755 "$BIN/$1"
}
mkstub insmod 'case "$1" in *wlan_drv_gen4m.ko) mkdir -p "$NET_SYS/${STUB_IF:-wlan0}/wireless" ;; esac'
mkstub ifconfig '
if [ "$#" -eq 1 ] && [ -f "$W/addr" ]; then
    echo "$1: flags=4163<UP>"
    echo "          inet addr:$(cat "$W/addr")  Bcast:192.168.1.255  Mask:255.255.255.0"
    echo "          inet6 addr: fe80::1/64 Scope:Link"
fi
[ "$2" = down ] && rm -f "$W/addr"
exit 0'
mkstub wpa_supplicant ': > "$W/wpa_running"; [ -f "$W/can_assoc" ] && : > "$W/assoc"; exit 0'
mkstub wpa_cli '
case "$3" in
    status) if [ -f "$W/assoc" ]; then echo "wpa_state=COMPLETED"; echo "ssid=TestNet"; else echo "wpa_state=SCANNING"; fi ;;
    terminate) rm -f "$W/assoc" "$W/wpa_running" ;;
esac
exit 0'
mkstub pkill '[ -f "$W/wpa_running" ]'
mkstub killall 'exit 0'
mkstub dhcpcd '[ "$1 $2" = "-d -k" ] && exit 0; [ -f "$W/lease" ] && echo 192.168.1.50 > "$W/addr"; exit 0'
mkstub udhcpc '[ -f "$W/lease" ] && echo 192.168.1.50 > "$W/addr"; exit 0'
mkstub ip 'exit 1'
mkstub sleep 'exit 0'
# usleep is called in every wait loop: no logging.
printf '#!/bin/sh\nexit 0\n' > "$BIN/usleep"
chmod 755 "$BIN/usleep"

# setup NAME: a fresh fake device under $T/NAME with a saved network and a powered-off radio.
setup() {
    W=$T/$1
    mkdir -p "$W/net" "$W/kobo"
    : > "$W/stub.log"
    : > "$W/proc_modules"
    echo 0 > "$W/wmtWifi"
    : > "$W/wmt_dbg"
    printf 'ctrl_interface=/var/run/wpa_supplicant\nnetwork={\n\tssid="TestNet"\n\tpsk="x"\n}\n' > "$W/kobo/wpa_supplicant.conf"
    : > "$W/etc.conf"
    touch "$W/can_assoc" "$W/lease"
    export W
}

# run_script SCRIPT [VAR=VALUE ...]: run it against the current fake device; stdout in
# $W/out, stderr in $W/err, exit code in $RC.
run_script() {
    S=$1
    shift
    env -i PATH="$BIN:$PATH" W="$W" HOME="$W" \
        NET_SYS="$W/net" WMT_DEV="$W/wmtWifi" WMT_DBG="$W/wmt_dbg" PROC_MODULES="$W/proc_modules" \
        KMOD_PATH="$W/kmod" DHCPCD="$BIN/dhcpcd" \
        WPA_CONF_KOBO="$W/kobo/wpa_supplicant.conf" WPA_CONF_ETC="$W/etc.conf" \
        "$@" sh "$DEV/$S" > "$W/out" 2> "$W/err" < /dev/null
    RC=$?
}
last_err() { grep . "$W/err" | tail -n 1; }

echo "syntax"
check sh -n "$DEV/wifi-enable.sh"
check sh -n "$DEV/wifi-disable.sh"

echo "(a) success: stdout is exactly the address, documented command order"
setup a
run_script wifi-enable.sh
eq "$RC" 0 "(a) exit code"
eq "$(cat "$W/out")" 192.168.1.50 "(a) stdout"
has "$W/err" "wifi-enable.sh: powered on"
has "$W/err" "joined 'TestNet'"
has "$W/err" "wpa_supplicant -D nl80211  -i wlan0"
before "$W/stub.log" "insmod $W/kmod/wmt_drv.ko [wmt=0]" "insmod $W/kmod/wmt_chrdev_wifi.ko"
before "$W/stub.log" "insmod $W/kmod/wmt_chrdev_wifi.ko" "insmod $W/kmod/wmt_cdev_bt.ko"
before "$W/stub.log" "insmod $W/kmod/wmt_cdev_bt.ko" "insmod $W/kmod/wlan_drv_gen4m.ko [wmt=0]"
before "$W/stub.log" "insmod $W/kmod/wlan_drv_gen4m.ko" "sleep 1 [wmt=0]"
before "$W/stub.log" "sleep 1 [wmt=0]" "ifconfig wlan0 up [wmt=1]"
before "$W/stub.log" "ifconfig wlan0 up" "wpa_supplicant -D nl80211 -i wlan0 -c $W/kobo/wpa_supplicant.conf -C /var/run/wpa_supplicant -B"
before "$W/stub.log" "wpa_supplicant -D nl80211" "wpa_cli -i wlan0 status"
before "$W/stub.log" "wpa_cli -i wlan0 status" "dhcpcd -d -t 30 -w wlan0"
eq "$(cat "$W/wmtWifi")" 1 "(a) radio left on"
eq "$(cat "$W/wmt_dbg")" "7 9 1" "(a) last wmt_dbg write"
lacks "$W/stub.log" "terminate"

echo "(a2) no Kobo config: /etc config with -s, udhcpc without dhcpcd"
setup a2
rm "$W/kobo/wpa_supplicant.conf"
printf 'network={\n ssid="x"\n}\n' > "$W/etc.conf"
run_script wifi-enable.sh DHCPCD="$W/missing-dhcpcd"
eq "$RC" 0 "(a2) exit code"
eq "$(cat "$W/out")" 192.168.1.50 "(a2) stdout"
has "$W/stub.log" "wpa_supplicant -D nl80211 -s -i wlan0 -c $W/etc.conf"
has "$W/stub.log" "udhcpc -S -i wlan0 -s /etc/udhcpc.d/default.script -t 15 -T 2 -n -q"
lacks "$W/stub.log" "dhcpcd"

echo "(a3) driver names the interface differently: the single wireless interface is used"
setup a3
run_script wifi-enable.sh STUB_IF=wlan9
eq "$RC" 0 "(a3) exit code"
has "$W/err" "interface wlan0 not found, using wlan9"
has "$W/stub.log" "ifconfig wlan9 up"

echo "(b) no saved network: user sentence, nothing powered on"
setup b
printf 'ctrl_interface=/var/run/wpa_supplicant\n# network={ is only a comment\n' > "$W/kobo/wpa_supplicant.conf"
run_script wifi-enable.sh
check test "$RC" -ne 0
eq "$(last_err)" "wifi-enable.sh: FAILED: No saved Wi-Fi network. Connect to Wi-Fi once in Kobo's software, then try again." "(b) last stderr line"
eq "$(cat "$W/out")" "" "(b) stdout"
lacks "$W/stub.log" "insmod"
eq "$(cat "$W/wmtWifi")" 0 "(b) radio untouched"
setup b2
rm "$W/kobo/wpa_supplicant.conf"
run_script wifi-enable.sh
check test "$RC" -ne 0
has "$W/err" "FAILED: No saved Wi-Fi network."

echo "(c) never associates: sentence, powered off again"
setup c
rm "$W/can_assoc"
run_script wifi-enable.sh
check test "$RC" -ne 0
eq "$(last_err)" "wifi-enable.sh: FAILED: Could not join a saved Wi-Fi network. Check that the network is in range." "(c) last stderr line"
eq "$(cat "$W/out")" "" "(c) stdout"
has "$W/stub.log" "wpa_cli -i wlan0 terminate"
has "$W/stub.log" "ifconfig wlan0 down"
before "$W/stub.log" "wpa_cli -i wlan0 status" "wpa_cli -i wlan0 terminate"
eq "$(cat "$W/wmtWifi")" 0 "(c) 0 written to the wmt device"
has "$W/err" "powered off"

echo "(d) associates but no address"
setup d
rm "$W/lease"
run_script wifi-enable.sh
check test "$RC" -ne 0
eq "$(last_err)" "wifi-enable.sh: FAILED: Joined the network but got no address." "(d) last stderr line"
eq "$(cat "$W/out")" "" "(d) stdout"
has "$W/stub.log" "dhcpcd -d -k wlan0"
eq "$(cat "$W/wmtWifi")" 0 "(d) 0 written to the wmt device"

echo "(e) wrong platform or module: exit 2, nothing run"
setup e
run_script wifi-enable.sh PLATFORM=ntx508
eq "$RC" 2 "(e) enable, wrong platform"
run_script wifi-enable.sh WIFI_MODULE=moal
eq "$RC" 2 "(e) enable, wrong module"
run_script wifi-disable.sh PLATFORM=ntx508
eq "$RC" 2 "(e) disable, wrong platform"
eq "$(wc -c < "$W/stub.log" | tr -d ' ')" 0 "(e) stub log size"
eq "$(cat "$W/wmtWifi")" 0 "(e) radio untouched"

echo "(f) disable when already off"
setup f
run_script wifi-disable.sh
eq "$RC" 0 "(f) exit code, radio file present"
eq "$(cat "$W/wmtWifi")" 0 "(f) radio file"
rm "$W/wmtWifi"
run_script wifi-disable.sh
eq "$RC" 0 "(f) exit code, no wmt device at all"
check test ! -e "$W/wmtWifi"
setup f2
chmod 444 "$W/wmtWifi"
if [ "$(id -u)" -ne 0 ]; then
    run_script wifi-disable.sh
    check test "$RC" -ne 0
    eq "$(last_err)" "wifi-disable.sh: FAILED: Could not switch Wi-Fi off." "(f2) last stderr line"
fi
chmod 644 "$W/wmtWifi"

echo "(g) disable after enable"
setup g
run_script wifi-enable.sh
eq "$(cat "$W/wmtWifi")" 1 "(g) radio on after enable"
: > "$W/stub.log"
run_script wifi-disable.sh
eq "$RC" 0 "(g) disable exit code"
eq "$(cat "$W/wmtWifi")" 0 "(g) 0 written"
has "$W/stub.log" "dhcpcd -d -k wlan0"
has "$W/stub.log" "killall -q -TERM udhcpc default.script"
before "$W/stub.log" "wpa_cli -i wlan0 terminate" "ifconfig wlan0 down"
has "$W/err" "wifi-disable.sh: powered off"
run_script wifi-disable.sh
eq "$RC" 0 "(g) second disable exit code"

echo "(h) idempotent enable: already connected"
setup h
mkdir -p "$W/net/wlan0/wireless"
: > "$W/assoc"
echo 10.0.0.7 > "$W/addr"
run_script wifi-enable.sh
eq "$RC" 0 "(h) exit code"
eq "$(cat "$W/out")" 10.0.0.7 "(h) stdout"
lacks "$W/stub.log" "insmod"
eq "$(cat "$W/wmtWifi")" 0 "(h) radio file untouched"

echo
echo "$PASS checks passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
