# Folio on the device

How Folio starts, sleeps, exports USB storage and returns to Kobo's software
on a Kobo Clara BW (`PRODUCT=spaBW`, `PLATFORM=mt8113t-ntx`). The scripts
are in `device/`; on the Kobo they live in `/mnt/onboard/.adds/folio/`.

## Launch

`device/nm-folio` is the NickelMenu entry:

```
menu_item : main : Folio : cmd_spawn : quiet : exec /mnt/onboard/.adds/folio/folio.sh
```

`folio.sh` then:

1. Copies itself to `/tmp/folio` and re-runs from there. Folio must not keep
   `/mnt/onboard` busy, because USB transfer unmounts it. The binary, the
   USB and Wi-Fi scripts and the live log also run from `/tmp/folio` (the
   Wi-Fi scripts are copied in a separate step, so a failure there never
   affects the binary or USB transfer).
2. Rotates `folio.log` if it is over 256 KiB.
3. Runs a pending boot install or uninstall (see below), while Nickel is
   still up so the screen works if something fails.
4. Stops Nickel and its helper processes.
5. Turns Wi-Fi off. Kobo's software leaves the radio powered, and its driver
   then holds a wake lock that makes every suspend return at once.
6. Runs the binary with `--root /mnt/onboard`, the state folder and the fonts
   folder, logging to `/tmp/folio/folio.log`.
7. When the binary exits, remounts the partition if it was left exported,
   runs `wifi-disable.sh` so a crash during a Wi-Fi session never leaves the
   radio on, appends the log to `.adds/folio/folio.log`, and acts on the exit code:

| Code | Meaning | Launcher does |
| --- | --- | --- |
| `0` | Normal exit | Start Nickel |
| `42` | Finger held at boot | Start Nickel |
| `43` | New build on the partition | Run the new `folio.sh --reloaded` |
| `44` | Power button held for two seconds, or asleep past the power-off time | `poweroff` |
| other | Crash or error | At boot (`--boot`): wait 1 s and run `folio.sh --boot --reloaded` again, at most 3 times since power-on, if `/mnt/onboard` is mounted; otherwise (or from the menu) start Nickel |

The relaunch count is kept in `/tmp/folio-crashes` (tmpfs, so a restart resets
it). Each relaunch logs `=== folio crashed with status N, relaunch K of 3`; the
crash after the third logs `=== folio crashed 3 times since boot, handing over
to Kobo's software`. A relaunch does not change `boot-count`: only the boot gate
raises it. `sh tests/folio_sh_test.sh` tests the decision.

Every path ends in `nickel.sh`, which recreates what the Kobo start-up
script sets up (paths, the hardware-status pipe, Wi-Fi down, the boot
animation) and starts `hindenburg` and `nickel`.

The launcher has a watchdog that would kill a hung Folio, but it is disabled
(`WATCHDOG_SECS=0`).

## Boot straight into Folio

Optional. It changes the root file system, so read this section first.
Stage 1 patches two Kobo start-up scripts, `/etc/init.d/rcS` and
`/etc/init.d/rcK`, in three places. The kernel, the boot loader and the
recovery partition are not touched, and Kobo's software still does everything
else (including its own firmware updates).

### The three patches

1. **Gate (`rcS`).** The two adjacent lines that start `hindenburg` and
   `nickel` are replaced with:

   ```sh
   if [ -x /usr/local/folio/boot-gate.sh ] && /usr/local/folio/boot-gate.sh; then
       :
   else
       /usr/local/Kobo/hindenburg &
       LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
   fi
   ```

2. **Reset guard (`rcS`).** On every cold boot `rcS` runs `dosfsck` on the
   user partition (up to four times) and asks `pickel should-factory-reset`.
   If the check fails four times, the helper fails, or `pickel` is missing,
   it shows Kobo's factory-reset prompt; a tap on it switches to the recovery
   partition, which wipes the device. A check can fail on a healthy partition
   (for example after an unclean shutdown), and with the gate in place the
   prompt is easy to hit. The line `if [ $? != 0 ] || [ $FS_CORRUPT == 1 ] ||
   [ $FORCE_FACTORY_RESET == 1 ]; then` becomes:

   ```sh
   if /usr/local/folio/reset-guard.sh $? $FS_CORRUPT $FORCE_FACTORY_RESET $ONBOARD_PARTITION; then
   ```

   `reset-guard.sh` exits 0 ("show the prompt") only if the partition cannot
   be mounted: it tries three read-only mounts, one second apart, and unmounts
   again. Any other outcome (flags all clear, partition mounts, already
   mounted, bad arguments) exits 1 and `rcS` carries on booting. Because a
   missing or broken guard makes the `if` false, the failure direction is also
   "carry on". The guard never writes to the partition. It logs one line to
   `/tmp/folio-reset-guard.log` (flag values and date); `boot-gate.sh` copies
   it to `.adds/folio/reset-guard.txt` once the storage is mounted.

3. **Shutdown (`rcK`).** The last line, `dosfsck -a -w $(onboard_partition
   $PLATFORM)`, repairs the partition even when `umount -a -r` could not
   unmount it, which can corrupt a partition that is still in use. It becomes
   `grep -q ' /mnt/onboard ' /proc/mounts || dosfsck -a -w $(onboard_partition
   $PLATFORM)`: the check runs only after the partition was unmounted.

Each patched line must occur exactly once, as a whole line (the gate lines
also adjacent, the `rcK` line last). Firmware 4.41 and 4.46 have the same
lines; `tests/fixtures` holds both `rcS` versions and the 4.46 `rcK`.

### Install

Over USB, using a flag file:

1. Create an empty file `.adds/folio/install-boot`.
2. Start Folio from the menu. The launcher runs `boot/install-boot.sh`,
   deletes the flag, and writes the result to `.adds/folio/boot-install.log`.

Or through the root hook (see "Root hook"): copy
`.adds/folio/boot/run-once-install.sh` to `.adds/folio/run-once.sh` and
restart. The job runs `install-boot.sh`, appends to `boot-install.log` and
prints the output, which also lands in `run-once.log`. With the hook the
environment is nearly empty, so the installer derives `PLATFORM`
(`ntx_hwconfig -S 1 -p /dev/mmcblk0p6 CPU`, plus `-ntx`) and `PRODUCT`
(the output of `/bin/kobo_config.sh`, plus `kobo_config.sh --odm`) the way
`rcS` does.

Either way the installer also creates `.adds/folio/boot-stock`, so the next
restart still goes to Kobo's software. Delete that file over USB to switch.

It refuses to run unless `PLATFORM` is `mt8113t-ntx` and `PRODUCT` is `spaBW`.
In 4.46 `rcS` sets `PRODUCT` to `spaBW` plus the ODM name from
`kobo_config.sh --odm`, which is empty on most boards but `TPV` for PCB
`E60V0*`; the installer accepts `spaBW` and `spaBW` plus that name, and checks
that `kobo_config.sh` itself says `spaBW`.

Before changing anything it builds all patched files beside the originals,
checks that each differs from the original in exactly the intended lines,
that each parses (`sh -n`) and that mode and owner are unchanged. It also
rebuilds each a second way and compares byte for byte. If any check fails,
nothing is changed. It then saves the originals in three forms:

- `/etc/init.d/rcS.stock` and `/etc/init.d/rcK.stock`
- `.adds/folio/boot-backup/rcS.stock` and `rcK.stock`, each with a checksum
- `.adds/folio/boot-backup/KoboRoot.tgz`, which holds the two stock files
  (`./etc/init.d/rcS` and `./etc/init.d/rcK`, mode 755) and nothing else, so
  Kobo's own updater can restore both

and installs `/usr/local/folio/boot-gate.sh` and `reset-guard.sh`, then moves
the new `rcK` and then the new `rcS` into place, syncing in between.
Running it again on a finished install checks it and reports "already
installed". An older install that has only the gate (no reset guard) is
refused: uninstall it first.

### The gate

`boot-gate.sh` is called from the patched `rcS`. It returns success only if
Folio is taking over; anything else makes `rcS` start Kobo's software as
before. It starts Kobo's software when:

- `/mnt/onboard` is not mounted;
- `.adds/folio/boot-stock` exists;
- the binary or launcher is missing or empty;
- `.adds/folio/boot-count` is 2 or more, meaning two starts in a row did not
  reach a healthy state;
- the counter cannot be written.

Otherwise it adds one to the counter and starts `folio.sh --boot` in the
background. If the launcher ends without having started Nickel, the gate
starts Nickel itself. The reason for any fallback is written to
`.adds/folio/boot-fallback.txt`.

With `--boot`, Folio checks the touch screen for 1.5 seconds before drawing
anything. A finger on the screen makes it exit so Kobo's software starts.

### Getting back to Kobo's software

| Situation | Do this |
| --- | --- |
| Once | Hold a finger on the screen during start-up |
| Always, keeping the patches | Create `.adds/folio/boot-stock` |
| Remove the patches | Create `.adds/folio/uninstall-boot`, start Folio from the menu; or copy `boot/run-once-uninstall.sh` to `.adds/folio/run-once.sh` and restart |
| Remove the patches without Folio | Copy `.adds/folio/boot-backup/KoboRoot.tgz` to `.kobo/KoboRoot.tgz`, restart |
| Folio stopped starting at boot | Delete `.adds/folio/boot-count` |

`uninstall-boot.sh` first checks both saved copies (no patch in them, `sh -n`,
checksum), and only then restores `rcS` and `rcK` and removes
`boot-gate.sh` and `reset-guard.sh` from `/usr/local/folio`. It leaves
`hook.sh` and `hook-run.sh` there, and removes the folder only if it is then
empty. It leaves the flag and backup files in `.adds/folio/`.

A Kobo firmware update replaces `rcS` and `rcK`. Afterwards the installer
refuses to overwrite the saved originals if they no longer match; decide by
hand which copy to keep.

`sh tests/boot_patch_test.sh` runs the scripts on a computer against the real
`rcS` of firmware 4.41.23145 and 4.46 and the 4.46 `rcK` (there is no 4.41
`rcK`, so both runs use the 4.46 one) in a scratch folder. It also runs the
patched reset-guard region of `rcS` and the tail of `rcK` against stub
commands (this part needs `bash`, because `rcS` uses `[ a == b ]`). Not
tested off the device: a real boot, the real `ntx_hwconfig` and `mount`
behaviour.

## Power

Hardware access is in `src/hw/kobo.rs`:

| What | Path |
| --- | --- |
| Battery | `/sys/class/power_supply/bd71827_bat/` |
| Brightness | `/sys/class/backlight/mxc_msp430.0/brightness` |
| Warmth | `/sys/class/backlight/lm3630a_led/color` (if present) |
| Status light | `/sys/class/leds/LED/` |
| Suspend | `/sys/power/state-extended`, `/sys/power/state` |
| Wake alarm | `/sys/class/rtc/rtc0/wakealarm` |

Suspend follows the sequence used by Plato and KOReader: write `1` to
`state-extended`, wait two seconds, sync, write `mem` to `state`. The kernel
refuses that write until the screen has finished updating, so it is retried
up to 15 times, 400 ms apart. `state-extended` is always set back to `0`.

Suspend is never attempted while charging: on this platform it hangs the
kernel. Folio stays on the sleep screen with the light off instead.

After each suspend the log records how long the device slept, the interrupt
that woke it, active wake locks and the battery state.

The status light is set to follow the charger: steady while charging or
full, off otherwise.

The timings and the retry logic are described in
[architecture.md](architecture.md#power).

## USB transfer

`usb-enable.sh`:

1. Appends the session log to `.adds/folio/folio.log` so the computer sees
   it.
2. Unmounts `/mnt/onboard`, up to three tries. It never uses a lazy unmount:
   with files still open, both sides would write. On failure it logs which
   processes hold the partition.
3. Creates a USB gadget (`g1`) with one mass-storage function backed by the
   partition, using Kobo's vendor and product IDs, and binds it to the USB
   controller.
4. On any failure, removes the gadget, remounts the partition and exits with
   an error. It does not leave the partition unmounted.

`usb-disable.sh` removes the gadget, runs `fsck.vfat -a` on the partition,
and remounts it with the same options Kobo uses. A failed check is logged
and does not stop the remount.

Folio leaves transfer mode when the computer ejects the drive, when power
has been absent for two seconds, or when you tap **Disconnect**.

Parts of the USB setup are marked `GUESS` in the scripts: the kernel module
paths and the `removable` flag.

A transfer starts only from the USB button in the library menu while plugged
into a computer; plugging in does nothing, and never wakes the device. The
transfer ends when the computer ejects the drive (recommended), the cable is
unplugged, or Disconnect is tapped. The button tells a computer from a
charger by extcon `USB=1` or `charger_type` `SDP`/`CDP` (see
architecture.md).

## Wi-Fi transfer

`deploy.sh` installs the Wi-Fi scripts only when run as `FOLIO_WIFI=1 ./deploy.sh`
(Folio shows its Wi-Fi button only when they are on the device); scripts
already there are left alone.

Wi-Fi is on only during a transfer session. Kobo's driver holds a wake lock
while the radio is powered, which stops the device sleeping (see step 5 of
the launch). The launcher turns the radio off at start-up with its own
inline copy of the power-off steps, and Folio turns it on only for a session.

Folio has no network picker or password entry. The network must already have
been joined once in Kobo's software; `wifi-enable.sh` uses the saved list.

`wifi-enable.sh` (run as `sh wifi-enable.sh`, working directory `/`; the last
line on stdout is the IPv4 address, everything else goes to stderr):

1. Refuses unless the platform is `mt8113t-ntx` and the Wi-Fi module is
   `wlan_drv_gen4m` (exit 2). Missing `PLATFORM`, `WIFI_MODULE` and
   `INTERFACE` default to `mt8113t-ntx`, `wlan_drv_gen4m` and `wlan0`.
2. If the interface already has an address and `wpa_supplicant` reports
   `COMPLETED`, prints the address and stops.
3. Picks the saved networks: `/mnt/onboard/.kobo/wpa_supplicant.conf` if it
   exists, otherwise `/etc/wpa_supplicant/wpa_supplicant.conf` with `-s`
   (KOReader's rule). With no `network=` block it fails with "No saved Wi-Fi
   network" before touching the radio.
4. Powers on like KOReader's `enable-wifi.sh`: loads `wmt_drv`,
   `wmt_chrdev_wifi`, `wmt_cdev_bt` and `wlan_drv_gen4m` from
   `/drivers/mt8113t-ntx/mt66xx` if `/proc/modules` lacks them (250 ms after
   each), writes the `/proc/driver/wmt_dbg` sequence, writes `1` to
   `/dev/wmtWifi`, waits up to 4 s for the interface and brings it up.
5. Starts `wpa_supplicant -D nl80211 -B` if none runs, waits up to 20 s for
   `wpa_state=COMPLETED`.
6. Gets an address: `dhcpcd -d -t 30 -w` if `/sbin/dhcpcd` exists, otherwise
   `udhcpc -n -q` in the foreground; waits up to 10 s for it to show on the
   interface.
7. Logs the network name, prints the address, exits 0.

On any failure it runs the power-off steps, then ends with a plain
`FAILED:` line, which Folio shows on screen.

`wifi-disable.sh` releases DHCP (`dhcpcd -k`, kills `udhcpc`), runs
`wpa_cli terminate`, takes the interface down, waits 0.2 s and writes `0` to
`/dev/wmtWifi`. Modules are never unloaded on this platform. It is idempotent
and exits 0 when the radio is off, even if it was never on. It skips
KOReader's `resolv.conf` save and restore.

Marked `GUESS` and untested on the device:

- the interface name (`wlan0`; if it is missing and exactly one wireless
  interface exists, that one is used and logged);
- that firmware 4.41 keeps saved networks in one of the two files above;
- `env -u LD_LIBRARY_PATH` in busybox (used if it works, plain call if not);
- that `/sbin/dhcpcd` exists (the `udhcpc` branch is Plato's);
- how long `/dev/wmtWifi` takes to appear after the modules load.

To debug, read `folio.log`: the scripts' lines are prefixed `wifi-enable.sh:`
and `wifi-disable.sh:`, and the launcher logs `=== running wifi-disable.sh`
after the binary exits. `sh tests/wifi_scripts_test.sh` runs both scripts on a
computer against stub commands.

## Probe

`device/probe.sh` collects the facts needed to decide how far Kobo's stock
system can be replaced: partition table, boot chain, signed-boot hints in
`dmesg`, the recovery and factory-reset scripts, kernel modules and the
userland tools. It is read-only: it only reads, writes only into its output
directory, and never mounts, loads or kills anything. It leaves out the Wi-Fi
password (only whether `wpa_supplicant.conf` exists, its size and its
`network=` count), the Kobo database and the serial number (masked as
`<serial>`, as are the last three MAC octets). The raw 64 KiB headers it copies
cannot be masked.

Run it from a root shell, or add a NickelMenu line:

```
sh /mnt/onboard/.adds/folio/probe.sh
menu_item : main : Folio probe : cmd_spawn : quiet : exec sh /mnt/onboard/.adds/folio/probe.sh
```

The result is `.adds/folio/probe/probe-YYYYmmdd-HHMMSS/`: `report.txt`
(sections, each command followed by its output and exit status, a summary at
the end) and `raw/` (partition headers, `dmesg.txt`, `config.gz`). It refuses
to start with under 64 MiB free. `deploy.sh` does not copy it; copy it by
hand. `sh tests/probe_test.sh` runs it on a computer against a fake tree.

## Root hook

Runs one script as root without NickelMenu. Three files, installed from a
Kobo update tarball:

| File | Role |
| --- | --- |
| `/etc/udev/rules.d/97-folio.rules` | `KERNEL=="loop0"` rule that runs `hook.sh` |
| `/usr/local/folio/hook.sh` | Returns at once; starts `hook-run.sh` detached |
| `/usr/local/folio/hook-run.sh` | Once per boot: waits up to 60 s for `/mnt/onboard`, then acts |

GUESS (4.46, inferred from the 4.41 start-up script): the rule fires on the
late `udevadm trigger` at the end of Kobo's start-up, with `/mnt/onboard`
already mounted. It may fire several times; a lock in `/tmp` limits the work
to once per boot. Nothing happens if `.adds/folio/` does not exist.

- Run once: put `run-once.sh` in `.adds/folio/` and restart the Kobo. The
  file is deleted before it runs (a job that hangs or crashes the device
  never runs twice). Output goes to `run-once.log`, the exit status and
  every action to `hook.log` (both in `.adds/folio/`).
- Remove: create an empty `.adds/folio/remove-hook` and restart. The flag
  and the three files are deleted; this wins over a `run-once.sh`.
- Whether a Kobo firmware update or factory reset removes these files is
  unknown.
- Security: anyone who can write to the partition over USB can run code as
  root on the next restart. Same exposure as NickelMenu.
- Install: `sh tools/make-hook-tgz.sh` writes `target/hook/KoboRoot.tgz` and
  `MANIFEST.txt`. Copy the tarball to `.kobo/` on the Kobo and eject. The
  Kobo applies it and restarts by itself; do not interrupt it.
  `sh tests/hook_test.sh` tests it on a computer.

## Logs

The program writes timestamped lines to standard error. The launcher
captures them in `/tmp/folio/folio.log` and appends them to
`.adds/folio/folio.log` on exit and before each USB transfer. Other files in
`.adds/folio/`:

| File | Written by | Holds |
| --- | --- | --- |
| `boot-install.log` | launcher | Output of the boot installer and uninstaller |
| `boot-fallback.txt` | boot gate | Why the last boot went to Kobo's software |
| `reset-guard.txt` | boot gate | What the reset guard decided at the last boot |
| `boot-count` | boot gate, Folio | Unhealthy boot attempts in a row |
