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
   USB scripts and the live log also run from `/tmp/folio`.
2. Rotates `folio.log` if it is over 256 KiB.
3. Runs a pending boot install or uninstall (see below), while Nickel is
   still up so the screen works if something fails.
4. Stops Nickel and its helper processes.
5. Turns Wi-Fi off. Kobo's software leaves the radio powered, and its driver
   then holds a wake lock that makes every suspend return at once.
6. Runs the binary with `--root /mnt/onboard`, the state folder and the fonts
   folder, logging to `/tmp/folio/folio.log`.
7. When the binary exits, remounts the partition if it was left exported,
   appends the log to `.adds/folio/folio.log`, and acts on the exit code:

| Code | Meaning | Launcher does |
| --- | --- | --- |
| `0` | Exit button | Start Nickel |
| `42` | Finger held at boot | Start Nickel |
| `43` | New build on the partition | Run the new `folio.sh --reloaded` |
| `44` | Asleep past the power-off time | `poweroff` |
| other | Crash or error | Start Nickel |

Every path ends in `nickel.sh`, which recreates what the Kobo start-up
script sets up (paths, the hardware-status pipe, Wi-Fi down, the boot
animation) and starts `hindenburg` and `nickel`.

The launcher has a watchdog that would kill a hung Folio, but it is disabled
(`WATCHDOG_SECS=0`).

## Boot straight into Folio

Optional. It changes the root file system, so read this section first.

### Install

1. Over USB, create an empty file `.adds/folio/install-boot`.
2. Start Folio from the menu. The launcher runs `boot/install-boot.sh`,
   deletes the flag, and writes the result to `.adds/folio/boot-install.log`.
3. The installer also creates `.adds/folio/boot-stock`, so the next restart
   still goes to Kobo's software. Delete that file over USB to switch.

The installer refuses to run unless the device is a Clara BW and
`/etc/init.d/rcS` contains the two lines that start `hindenburg` and
`nickel`, exactly once and next to each other. It replaces them with:

```sh
if [ -x /usr/local/folio/boot-gate.sh ] && /usr/local/folio/boot-gate.sh; then
    :
else
    /usr/local/Kobo/hindenburg &
    LIBC_FATAL_STDERR_=1 /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
fi
```

Before changing anything it builds the new file beside the old one, checks
that the difference is exactly this block and that the result parses, and
saves the original in three forms:

- `/etc/init.d/rcS.stock`
- `.adds/folio/boot-backup/rcS.stock` with a checksum
- `.adds/folio/boot-backup/KoboRoot.tgz`, which Kobo's own updater can apply

It then installs `/usr/local/folio/boot-gate.sh` and renames the new `rcS`
into place. If any check fails, nothing is changed. Running it again reports
"already installed".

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
| Once | Hold a finger on the screen during start-up, or tap **Kobo** in the library menu |
| Always, keeping the patch | Create `.adds/folio/boot-stock` |
| Remove the patch | Create `.adds/folio/uninstall-boot`, start Folio from the menu |
| Remove the patch without Folio | Copy `.adds/folio/boot-backup/KoboRoot.tgz` to `.kobo/KoboRoot.tgz`, restart |
| Folio stopped starting at boot | Delete `.adds/folio/boot-count` |

`uninstall-boot.sh` restores `rcS` from a saved copy that it first checks,
then removes `/usr/local/folio`. It leaves the flag and backup files in
`.adds/folio/`.

A Kobo firmware update replaces `rcS`. Afterwards the installer refuses to
overwrite the saved originals if they no longer match; decide by hand which
copy to keep.

`sh tests/boot_patch_test.sh` runs both scripts on a computer against the
`rcS` from firmware 4.41.23145 (`tests/fixtures/rcS.stock`) in a scratch
folder.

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
paths, the `removable` flag, and the sysfs file used to tell a computer from
a charger. If that file is missing, any power source shows the prompt.

## Logs

The program writes timestamped lines to standard error. The launcher
captures them in `/tmp/folio/folio.log` and appends them to
`.adds/folio/folio.log` on exit and before each USB transfer. Other files in
`.adds/folio/`:

| File | Written by | Holds |
| --- | --- | --- |
| `boot-install.log` | launcher | Output of the boot installer and uninstaller |
| `boot-fallback.txt` | boot gate | Why the last boot went to Kobo's software |
| `boot-count` | boot gate, Folio | Unhealthy boot attempts in a row |
