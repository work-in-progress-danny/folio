# Architecture

Folio is one Rust binary with five dependencies: `fontdue` (glyph
rasterising), `quick-xml`, `zip`, `jpeg-decoder` and `png`. On Linux it also
uses `libc` and `memmap2`. The release build is static (`musl`), optimised for
size, with `panic = "abort"`.

Three traits separate the program from the device, each with a real and a
host implementation:

| Trait | Device | Host |
| --- | --- | --- |
| `Display` (`src/display/`) | `KoboDisplay`: `/dev/fb0` | `PngDisplay`, `NullDisplay` |
| `Input` (`src/input/`) | `KoboInput`: `/dev/input/event*` | `ScriptInput` |
| `Hw` (`src/hw/`) | `KoboHw`: sysfs | `FakeHw` |
| `Usb` (`src/usb.rs`) | `DeviceUsb`: sysfs and scripts | `FakeUsb` |

`--png` or `--no-png` selects the host set. Otherwise the device set is used,
which exists only on Linux.

## Event loop and views

`App::run` (`src/app.rs`) is a single loop: wait for an `Event`, let the USB
flow and power manager look at it first, then pass it to the current view.

Events: `Tap{x,y}`, `LongPress{x,y}`, `SwipeLeft/Right/Up/Down`, `Power`, `CoverClosed`,
`CoverOpened`, `Tick` (about once a second when idle) and `Quit`.

Only the reader handles `LongPress`. For every other view `App::run` turns it
into a `Tap` before the USB flow, power manager or view sees it.

Each screen implements `View` (`src/ui.rs`): `enter` draws the first frame,
`event` returns an `Action`, `tick` updates the status area, `resume` and
`redraw` repaint after an overlay or a wake. Actions drive navigation:

- `OpenBook`, `ToLibrary` replace the current view.
- `OpenSettings`, `OpenContents` keep the current view in a single parent
  slot; `CloseSettings`, `CloseContents` return to it.
- `OpenUsb`, `UsbTransfer`, `UsbDismiss`, `UsbDisconnect`, `UsbRetry` go to
  the USB state machine.
- `Exit` ends the program.

Views: `LibraryView`, `ReaderView`, `ContentsView`, `SettingsView`, the USB
views (`PromptView`, `StatusView`, `TransferView`, `FailView`) and a small
`ErrorView` for a book that cannot be opened. The sleep screen is drawn by
`src/power.rs`, not by a view.

`Ctx` is the shared context passed to every view: display, canvas, fonts,
settings, reading state, hardware, and the library root.

## Display

The canvas is 8-bit grayscale, 255 white. `Display::present(canvas, rect,
refresh)` sends one rectangle with one of three refresh kinds:

| `Refresh` | Kobo waveform | Used for |
| --- | --- | --- |
| `Full` | GC16, full update, waits for completion | Entering a view, waking, every 8th page turn |
| `Page` | AUTO, partial | Page turns, menu, status and settings updates |
| `Fast` | DU, partial | A debug tap marker only |

`KoboDisplay` maps `/dev/fb0` (32 bits per pixel required), writes each gray
value as BGRA, and triggers updates with the MediaTek `hwtcon` ioctls. The
screen size comes from the framebuffer. Host displays are fixed at 1072×1448.
Some screens position controls with pixel constants chosen for that size.

## Input

`KoboInput` polls three devices: touch (`/dev/input/event1`), power button
(`event2`) and the sleep-cover sensor (`event0`, optional). A one-second poll
timeout produces `Tick`.

Touch is single-finger. Raw coordinates are mapped in one function,
`map_touch`: swap the axes, then mirror X. A gesture is decided when the
finger lifts:

- moved more than 120 px mostly horizontally or vertically: a swipe;
- moved less than 40 px: a tap at the starting point, or a long press at the
  starting point if the finger was down for 0.5 s or more;
- anything else is ignored.

A long press is decided on lift, not while the finger is down. There is still
no multi-touch.

## From EPUB to pages

1. **Open** (`src/epub/mod.rs`). Read `META-INF/container.xml`, then the OPF
   for title, author and spine. Chapter text is not loaded yet. Zip entries
   are matched case-insensitively if the exact name is missing.
2. **Contents.** Use the EPUB 3 navigation document if there is one, else the
   EPUB 2 NCX, else make one entry per chapter from its first heading.
3. **Convert** (`src/epub/xhtml.rs`). Each chapter becomes a list of `Block`s
   (`src/doc.rs`): paragraph, heading, quote, list item or scene break, each
   made of spans that are plain, italic or bold. The parser is lenient and
   keeps whatever it read before an error. Nothing else from the markup
   survives.
4. **Promote headings** (`src/epub/headings.rs`). Some books mark chapter
   titles as plain paragraphs. A short paragraph near the top of a chapter
   becomes a heading if it matches a contents title, starts with a word like
   "Chapter", is a lone number, or has a heading-like class that the CSS
   centres or enlarges.
5. **Lay out** (`src/text.rs`). Greedy word wrap, one chapter at a time.
   Headings are bold, larger, and kept with the following text. Paragraphs
   get a first-line indent except after a heading or scene break.
6. **Paginate.** Lines fill the body height; a heading that would end a page
   moves to the next.

A reading position is `(chapter, block, word)`, not a page number, so it
stays correct when the font or size changes. Progress as a percentage is
computed from chapter sizes in bytes.

`folio --dump-toc book.epub` prints the contents and the heading decisions
for a book.

## Fonts and text drawing

`src/gfx.rs` holds the font catalogue and a glyph cache. Libertinus Serif is
compiled into the binary; every other family is loaded from the fonts
folder. The same family draws book text and the interface.

Only the active family's four faces and the built-in regular face stay in
memory. A glyph missing from a face is looked up in the family's regular
face, then the built-in one, then drawn as `?`.

## Stored data

Five tab-separated files in the state folder, each rewritten whole through
a temporary file and a rename:

- `settings.tsv`: `key<TAB>value`. Unknown keys are kept; bad values fall
  back to the default.
- `state.tsv`: one line per book: path, chapter, block, word, last-opened
  time, percent.
- `library.tsv`: path, size, modification time, title, author. A book is
  re-read only when its size or time changes.
- `covers.tsv`: path, cover style, variation, for books with a chosen cover.
- `marks.tsv`: path, chapter, block, word, for books with a marked word (long
  press a word in the reader; one per book).

## Power

`Pm::filter` (`src/power.rs`) sees every event while awake. The power
button, a closed cover, or enough idle ticks start `sleep()`:

1. Save, draw the sleep screen with a full refresh, turn the light off.
2. If charging, wait on the sleep screen without suspending.
3. Otherwise arm the clock alarm for the power-off deadline and suspend.
4. On return, a power-button or cover-open event within about three seconds
   is a real wake. Anything else is spurious: suspend again, up to five
   times in a row, then wait 30 seconds and start over. Folio never wakes the
   screen on its own because suspend failed.
5. If the deadline has passed, draw "Powered off" and exit with code 44; the
   launcher runs `poweroff`.
6. On a real wake, ignore input for half a second, redraw, restore the light.

Power and cover events are ignored on the USB screens, because the user
partition may be unmounted.

## USB transfer

`src/usb_flow.rs` is a state machine: Normal → Prompt → Transfer → Normal,
with a failure screen on either side. Starting a transfer drops every view
first so no file on the partition is open, then runs `usb-enable.sh`. Leaving
runs `usb-disable.sh`, reloads settings and state, and rescans the library.

After a transfer, `new_build_present` compares the running program and
scripts with the copies on the partition. If they differ, Folio exits with
code 43 and the launcher starts the new build.

## Boot health

When Folio is started at boot, the boot gate counts attempts in
`boot-count`. Folio resets the count to zero once the run looks healthy: 20
seconds, 20 ticks or 3 input events, whichever comes first. Two unhealthy
boots in a row make the gate start Kobo's software instead.
