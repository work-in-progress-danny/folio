# Folio

A small EPUB reader for the **Kobo Clara BW**, written in Rust. It runs
instead of Kobo's own software (Nickel) while you read, draws straight to the
e-ink framebuffer, and hands the device back to Nickel when you exit.

Folio is a personal work in progress. It supports one device, one book format
and one way of laying out text. Read [Risks](#risks-and-recovery) before
putting it on a device you care about.

| Library | Library menu | Reader |
| :---: | :---: | :---: |
| <img src="docs/screenshots/library.png" width="260" alt="Library screen with a Continue reading card, recent books and the full list by author"> | <img src="docs/screenshots/library-menu.png" width="260" alt="Library menu with Aa Text, USB and Wi-Fi buttons above the backlight and refresh keys and the light and warmth cells"> | <img src="docs/screenshots/reader.png" width="260" alt="A page of Pride and Prejudice in the reader"> |
| **Reader menu** | **Backlight off** | **Contents** |
| <img src="docs/screenshots/reader-menu.png" width="260" alt="Reader menu: title, progress and Library, Index, Text and Cover buttons at the top; Go to mark, the backlight and refresh keys and the light and warmth cells at the bottom, with the page between"> | <img src="docs/screenshots/reader-menu-backlight-off.png" width="260" alt="Reader menu with the backlight switched off: the bulb key is white and unlit"> | <img src="docs/screenshots/contents.png" width="260" alt="Table of contents with the current chapter marked"> |
| **Text settings** | **Sleep screen, book open** | **Sleep screen, no book** |
| <img src="docs/screenshots/settings.png" width="260" alt="Text settings with size, spacing, auto sleep and a font list"> | <img src="docs/screenshots/sleep.png" width="260" alt="Sleep screen with generated ASCII art, the book title and a Sleeping status box"> | <img src="docs/screenshots/sleep-poster.png" width="260" alt="Sleep screen with a pixel-art poster of a classical painting, the FOLIO title and a Sleeping status box"> |

Screenshots are rendered on a computer with `--png` at the device's
1072×1448 resolution, using public-domain books from Project Gutenberg.

## What it does

- **Library.** Scans the whole user partition for `.epub` files and shows
  "Continue reading", recent books, then every book A–Z by author, with
  reading progress.
- **Reader.** Paginated text with page turns by tap or swipe, a table of
  contents, and a reading position that survives font and size changes.
- **Mark.** Long-press a word in the reader to mark where you stopped; it
  gets a gray box. Long-press it again to remove the mark.
- **Text settings.** Font family, size, line spacing. Nine font families ship
  with it, plus one built into the binary.
- **Frontlight.** Brightness, and warmth on hardware that has it, set with
  twenty tappable cells each. A backlight key switches the light off and on
  without losing the levels, and a refresh key beside it gives the screen a
  full refresh to clear ghosting.
- **Sleep.** A short press of the power button, the sleep cover, or an idle
  timeout suspend the device. Holding the power button for two seconds powers
  it off; after three hours asleep it powers off by itself. With no book open, the
  sleep screen shows one of ten built-in pixel-art posters of classical paintings.
- **USB transfer.** Exports the user partition to a computer as a USB drive
  without leaving Folio. It starts by itself when a computer connects.
- **Wi-Fi transfer.** Serves a small web page over your Wi-Fi so a phone or
  computer can upload, download and delete books. Wi-Fi is on only for the
  session.
- **Hot reload.** A new build copied over USB starts by itself when you eject.
- **Boot into Folio (optional).** A patch to the Kobo start-up script that
  starts Folio instead of Nickel, with several ways back.

## What it does not do

- Only `.epub`, including Kobo's `.kepub.epub` (as calibre sends them). No PDF, no DRM.
- No images, SVG, MathML, hyperlinks or footnote pop-ups. Tables become text
  with ` | ` between cells.
- Text is left-aligned and ragged-right: no justification, no hyphenation.
- Book CSS is read only for italic, bold, centring and "larger than body",
  and the last two only help detect headings. Fonts embedded in a book are
  not used.
- Books must be UTF-8. Other encodings show replacement characters.
- Heading detection for books that mark titles as plain paragraphs uses
  English keywords ("Chapter", "Part", …).
- No network except during Wi-Fi transfer. Folio turns the radio off otherwise.
- No dictionary, search, highlights or notes. One mark per book, no bookmark list.
- Only the Kobo Clara BW (`spaBW`, platform `mt8113t-ntx`). Device paths are
  hard-coded.

## Status

Everything is committed on `main`, and the build there passes its tests and
clippy. The screenshots and the usage notes below show the current interface.
A book's own cover image is not shown.

## Requirements

**Device**

- Kobo Clara BW. The boot patch was written against firmware 4.41.23145.
- [NickelMenu](https://pgaskin.net/NickelMenu/) installed. Folio is started
  from a NickelMenu entry, and the deploy script expects `.adds/nm/` to exist.

**Computer**

- Rust through `rustup`, with the ARM target:

  ```sh
  rustup target add armv7-unknown-linux-musleabihf
  ```

  The linker is `rust-lld`, which ships with Rust, so no ARM cross-compiler is
  needed.
- `deploy.sh` assumes macOS: the Kobo mounted at `/Volumes/KOBOeReader` and
  Homebrew's `rustup`. On another system, copy the same files by hand.

## Install

1. Plug the Kobo into the computer and choose to connect, so it mounts as
   `KOBOeReader`.
2. Run:

   ```sh
   ./deploy.sh
   ```

   This builds the release binary and copies it, the launcher scripts, the
   boot scripts, the fonts and the NickelMenu entry to the device. The
   default is a production build, which writes no log; `./deploy.sh --dev`
   installs a development build that logs to `.adds/folio/folio.log`.
3. Eject the Kobo.
4. Open the NickelMenu menu on the Kobo and choose **Folio**.

To update later, open **USB** from Folio's library menu, run
`./deploy.sh`, and eject. Folio restarts into the new build by itself.

To uninstall, delete `.adds/folio/` and `.adds/nm/folio` from the device. If
you installed the boot patch, remove it first (see
[docs/device.md](docs/device.md#boot-straight-into-folio)).

### Files on the device

Everything lives on the user partition (`/mnt/onboard` on the device, the
`KOBOeReader` volume on a computer):

| Path | What |
| --- | --- |
| `.adds/folio/folio` | The program |
| `.adds/folio/folio.sh` | Launcher |
| `.adds/folio/nickel.sh` | Starts Kobo's software again |
| `.adds/folio/usb-enable.sh`, `usb-disable.sh` | USB transfer |
| `.adds/folio/boot/` | Boot gate, installer, uninstaller |
| `.adds/folio/fonts/<Family>/` | Reading fonts |
| `.adds/folio/settings.tsv` | Settings |
| `.adds/folio/state.tsv` | Reading position per book |
| `.adds/folio/library.tsv` | Cache of book titles and authors |
| `.adds/folio/folio.log`, `folio.old.log` | Log (rotated at 256 KiB). A production build adds only the launcher's lines and a fatal start-up error, if any; a `--dev` build logs everything. |
| `.adds/nm/folio` | NickelMenu entry |

Books can be anywhere on the partition. Folders and files whose names start
with a dot are skipped.

## Using it

### Library

| Action | Result |
| --- | --- |
| Tap a book | Open it |
| Swipe left or up, or tap the right half of the footer | Next page |
| Swipe right or down, or tap the left half of the footer | Previous page |
| Tap the menu icon, top right | Open the menu |

The menu has the frontlight controls (a backlight on/off key, then light and, where the hardware has it, warmth) and up to three buttons: **Aa Text**,
**USB** and **Wi-Fi** (only when the Wi-Fi scripts are installed). There is no
button to leave Folio. To get back to Kobo's software, create an empty file
`.adds/folio/boot-stock` on the Kobo's storage over USB and restart. To power
the device off, hold the power button for two seconds; Folio also powers off
by itself after a long sleep.

### Reader

| Action | Result |
| --- | --- |
| Tap the right two thirds of the page, or swipe left | Next page |
| Tap the left third, or swipe right | Previous page |
| Tap the top strip of the screen | Open the menu |
| Tap below the open menu, or swipe up or down | Close the menu |

The menu has two cards with the page between them. The top one shows the
book title, the current chapter, page and percentage above **Library**,
**Index**, **Aa Text** and **Cover** (choose the sleep-screen art for this
book). The bottom one has **Go to mark** (greyed out until you mark a word) and
the display controls: a key that switches the backlight on or off (the light
and warmth levels are kept), a refresh key that clears ghosting with a full
refresh, and a row of twenty cells for light and, where the hardware has it,
warmth. Tapping the last lit cell steps the level down by one. Tapping the page
between the cards closes the menu.

### Text settings

| Setting | Range | Default |
| --- | --- | --- |
| Size | 28–60 px, steps of 2 | 40 |
| Spacing (line height) | 1.20–1.80, steps of 0.05 | 1.45 |
| Auto sleep | Off, 5, 10, 15, 30 min | 5 min |
| Font | Any installed family | Libertinus Serif (built in) |

A font choice takes effect when you tap **Done**.

Two settings have no screen and are changed by editing `settings.tsv`
(`key<TAB>value`, one per line):

| Key | Meaning | Default |
| --- | --- | --- |
| `power_off_min` | Minutes asleep before powering off; `0` is never | `180` |
| `footer_clock` | `1` shows the time at the bottom of the page | `0` |

### Fonts

A font family is a folder in `.adds/folio/fonts/` holding `Regular`, `Italic`,
`Bold` and `BoldItalic` as `.ttf` or `.otf`. The folder name is the name shown
in the list. Add your own the same way. Shipped families: Atkinson
Hyperlegible Next, Bitter, Charis SIL, Gentium Book Plus, Libron, Literata,
Literata 7pt, Source Serif 4 and Sourcerer.

### Sleep and power

- A short press of the power button or closing a sleep cover puts the device
  to sleep. Pressing the power button or opening the cover wakes it.
- Holding the power button for two seconds powers the device off, as soon as
  the two seconds are up. It saves the reading position and shows
  "Powered off". The USB and Wi-Fi screens ignore the button.
- At 3% battery or less (and not charging) Folio saves the reading position
  and powers off the same way, showing "Battery empty / Charge the Kobo, then
  hold the power button to start". It checks at start-up, about once a minute
  while awake and after every wake from sleep, but never during USB or Wi-Fi
  transfer (it checks again when they end).
- While charging, Folio shows the sleep screen with the light off but does
  not suspend, because suspending on external power hangs this device's
  kernel.
- After `power_off_min` minutes asleep the device powers off and shows
  "Powered off / Hold the power button to start".

### USB transfer

Transfer starts only from **USB** in the library menu while the Kobo is
plugged into a computer (with no computer it says so and offers **Try
anyway**). Plugging a cable in, to a computer or a charger, awake or asleep,
does nothing by itself. In transfer mode the user partition is unmounted on
the device and exported as a USB drive. To finish, eject the drive on the
computer (recommended) or unplug the cable; Folio then returns to the library by
itself. **Disconnect** on the transfer screen first asks "Disconnect without
ejecting?" (**Back** or **Disconnect anyway**), because disconnecting before the
computer has ejected the drive can damage files still being copied. Folio then
checks the file system, remounts it and rescans the library.

Eject before unplugging. Both sides must not write to the partition at once.

### Wi-Fi transfer

**Wi-Fi** in the library menu turns Wi-Fi on, joins the saved network and shows
an address such as `http://192.168.1.23`. Open it in a browser on the same
network to list the books and upload, download or delete them. Tap **Done**
to stop; Folio also stops after 10 minutes without a request. Wi-Fi goes off
and the library is rescanned. The device does not sleep during a session.

There is no password: anyone on the network can reach the page while it is
up. The network must already be saved on the Kobo.

## Development

Folio runs on a computer with a fake display, scripted input and fake
hardware. `cargo host` is an alias for
`cargo run --target aarch64-apple-darwin --` (Apple Silicon; change the alias
in `.cargo/config.toml` for another host).

Render frames to PNG files:

```sh
cargo host --png out --root ~/Books --state-dir /tmp/folio-state \
  --fonts-dir device/fonts --script "tap:536,400;next:3;tap:500,60"
```

Each screen update writes `out/frame-NNN.png` (1072×1448). When the script
runs out, Folio quits.

### Command line

| Flag | Meaning |
| --- | --- |
| `--root <dir>` | Folder scanned for books. Default `/mnt/onboard` |
| `--state-dir <dir>` | Settings, positions, cache. Default: next to the binary |
| `--fonts-dir <dir>` | Folder of font families. Default: `fonts` next to the binary |
| `--font-dir <dir>` | Use this one family for this run |
| `--book <path>` | Open this book directly |
| `--png <dir>` | Host mode, write each frame as a PNG |
| `--no-png` | Host mode, discard frames |
| `--script "<events>"` | Scripted input for host mode |
| `--fake-usb-fail` | Host mode: make USB transfer fail |
| `--fake-wifi-fail` | Host mode: make Wi-Fi transfer fail |
| `--no-wifi` | Host mode: Wi-Fi transfer not installed (no Wi-Fi menu button) |
| `--serve` | Host mode: serve the Wi-Fi transfer page for `--root` and `--state-dir` on `http://127.0.0.1:8080` until killed |
| `--boot` | Started at boot: a held finger exits to Kobo |
| `--reloaded` | Restarted after a hot reload: skip the held-finger check |
| `--dump-toc <epub>` | Print the table of contents and heading analysis, then exit |

Script events are separated by `;`: `tap:X,Y`, `hold:X,Y` (long press), `swipeleft`, `swiperight`,
`swipeup`, `swipedown`, `power`, `coverclose`, `coveropen`, `tick`, `quit`,
`next:N` (N next-page taps), `usbplug`, `usbunplug`, `usbeject`. With
`--boot`, a first event of `hold` simulates a finger held at start-up.

Host-only environment variables: `FOLIO_FAKE_BATTERY` (`NN`, `NNc` for
charging, `--` for unreadable) and `FOLIO_FAKE_SLEEP_SECS` (seconds the fake
clock advances on each suspend).

Exit codes: `0` normal, `1` fatal error, `42` finger held at boot, `43`
restart into a new build, `44` power the device off.

### Tests

The default build target is ARM, so name the host target:

```sh
cargo test --target aarch64-apple-darwin
sh tests/boot_patch_test.sh
```

The Rust tests cover EPUB parsing, heading detection, layout, settings,
state, the power state machine, the USB flow, and whole-app runs driven by
scripts. The shell test runs the boot installer and uninstaller against a
copy of the real Kobo start-up script in a scratch folder.

### Source layout

| Path | What |
| --- | --- |
| `src/main.rs` | Arguments, backend selection |
| `src/app.rs` | Event loop, view switching, boot health marker |
| `src/ui.rs`, `src/menu.rs` | Shared drawing helpers, the `View` trait, the menu panel |
| `src/*_view.rs` | Library, reader, contents, settings, USB and Wi-Fi screens |
| `src/epub/` | EPUB container, XHTML to blocks, heading detection |
| `src/doc.rs`, `src/text.rs` | Document model, line breaking and pagination |
| `src/gfx.rs` | Grayscale canvas, fonts, glyph cache |
| `src/ascii_cover.rs`, `src/covers.rs`, `src/cover_view.rs` | Generated sleep-screen art and its picker |
| `src/library.rs`, `src/settings.rs`, `src/state.rs`, `src/marks.rs` | Book scan and the `.tsv` files |
| `src/power.rs` | Sleep, wake, power-off |
| `src/usb.rs`, `src/usb_flow.rs` | USB transfer |
| `src/wifi.rs`, `src/wifi_flow.rs`, `src/wifi_view.rs` | Wi-Fi transfer: radio, flow and screen |
| `src/wifi_server.rs` | The web server and its page |
| `src/display/`, `src/input/`, `src/hw/` | Device and host backends |
| `device/` | Scripts and fonts copied to the Kobo |
| `tests/` | Integration tests and fixtures |

More detail:

- [docs/architecture.md](docs/architecture.md): how the program is put
  together.
- [docs/device.md](docs/device.md): launch, boot patch, power and USB on the
  Kobo.

## Risks and recovery

- **Folio replaces Nickel while it runs.** The launcher stops Kobo's software
  and turns Wi-Fi off. Every exit from Folio, including a crash, restarts
  Nickel. A hang does not: the launcher's watchdog is switched off, so hold
  the power button to force the device off.
- **Nothing outside `.adds/` is changed** unless you install the boot patch.
- **The boot patch edits a system file** (`/etc/init.d/rcS`) on the root
  partition. It refuses to install on any other model or on a start-up script
  it does not recognise, keeps two copies of the original, and falls back to
  Kobo's software on any doubt. Ways back, in order of effort:
  1. Hold a finger on the screen while the device starts.
  2. Create an empty file `.adds/folio/boot-stock` over USB.
  3. Create an empty file `.adds/folio/uninstall-boot` and start Folio from
     the menu.
  4. Copy `.adds/folio/boot-backup/KoboRoot.tgz` to `.kobo/KoboRoot.tgz` and
     restart; Kobo's own updater restores the original script.
- **USB transfer unmounts the user partition.** Eject on the computer before
  unplugging.
- **Some USB details are guesses** marked `GUESS` in the scripts, and may
  behave differently on other firmware versions.

## Credits and licences

The suspend, Wi-Fi and USB sequences follow those in
[KOReader](https://github.com/koreader/koreader) and
[Plato](https://github.com/baskerville/plato); the touch mapping follows
[FBInk](https://github.com/NiLuJe/FBInk)'s device table.

Folio's own code is released under the [MIT License](LICENSE).

Fonts are not covered by it. Each family keeps its own licence, included
beside it in `assets/` and `device/fonts/` (mostly the SIL Open Font License).
