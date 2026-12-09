# Architecture

Folio is one Rust binary with five dependencies: `ab_glyph` (glyph
rasterising; it reads glyph outlines on demand, so opening a font costs almost
nothing), `quick-xml`, `zip`, `jpeg-decoder` and `png`. On Linux it also uses
`libc` and `memmap2`. The release build is static (`musl`), optimised for
speed (`opt-level = 3`), with `panic = "abort"`.

Five traits separate the program from the device, each with a real and a
host implementation:

| Trait | Device | Host |
| --- | --- | --- |
| `Display` (`src/display/`) | `KoboDisplay`: `/dev/fb0` | `PngDisplay`, `NullDisplay` |
| `Input` (`src/input/`) | `KoboInput`: `/dev/input/event*` | `ScriptInput` |
| `Hw` (`src/hw/`) | `KoboHw`: sysfs | `FakeHw` |
| `Usb` (`src/usb.rs`) | `DeviceUsb`: sysfs and scripts | `FakeUsb` |
| `Wifi` (`src/wifi.rs`) | `DeviceWifi`: scripts | `FakeWifi` |

Diagnostic logging (`log!`, `src/log.rs`) exists only in a build with the `dev`
feature (`deploy.sh --dev`; `cargo host` turns it on for host runs). The default
production build compiles every `log!` out, arguments included, and writes only
a fatal start-up error.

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
- `OpenUsb`, `UsbTransfer`, `UsbDismiss`, `UsbAskDisconnect`, `UsbKeep`, `UsbDisconnect`, `UsbRetry` go to
  the USB state machine.
- `OpenWifi`, `WifiDone`, `WifiDismiss` go to the Wi-Fi flow.
- `Exit` ends the program.

Views: `LibraryView`, `ReaderView`, `ContentsView`, `SettingsView`, the USB
views (`PromptView`, `StatusView`, `TransferView`, `ConfirmView`, `FailView`), `WifiView`
and a small `ErrorView` for a book that cannot be opened. The sleep screen is drawn by
`src/power.rs`, not by a view. With no book open it shows one of ten pixel-art posters embedded
from `assets/screensavers/` and drawn by `src/screensaver.rs`.

`Ctx` is the shared context passed to every view: display, canvas, fonts,
settings, reading state, hardware, and the library root.

## Display

The canvas is 8-bit grayscale, 255 white. `Display::present(canvas, rect,
refresh)` sends one rectangle with one of three refresh kinds:

| `Refresh` | Kobo waveform | Used for |
| --- | --- | --- |
| `Full` | GC16, full update, waits for completion | The first screen at launch, waking, every 8th page turn, sleep and power-off screens |
| `Page` | AUTO, partial | Opening and closing views (books, library, contents, settings, cover, USB, Wi-Fi), page turns, menu, status and settings updates |
| `Fast` | DU, partial | A debug tap marker only |

Views present a new screen with `Ctx::present_screen`, a partial update. It is a
full refresh only when `Ctx::flash_next` is set: for the first screen at launch
and for the redraw after waking, which replace Kobo's screen or the dark sleep
poster. Ghosting is only cleaned up while reading, by the full page turns.

`KoboDisplay` maps `/dev/fb0` (32 bits per pixel required), writes each gray
value as BGRA, and triggers updates with the MediaTek `hwtcon` ioctls. The
screen size comes from the framebuffer. Host displays are fixed at 1072×1448.
Some screens position controls with pixel constants chosen for that size.

## Input

`KoboInput` polls three devices: touch (`/dev/input/event1`), power button
(`event2`) and the sleep-cover sensor (`event0`, optional). A one-second poll
timeout produces `Tick`. The power key becomes `PowerDown` when pressed,
`Power` when released within two seconds (a short press), or `PowerHold` once
it has been down for two seconds (the poll timeout is shortened so this fires
with no other input); the release after a hold produces nothing.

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

`Pm::filter` (`src/power.rs`) sees every event while awake. A short power
press (`Power`), a closed cover, or enough idle ticks start `sleep()`.
`PowerHold` saves state like a sleep entry, draws "Powered off" and exits with
code 44. `PowerDown` is swallowed while awake. `sleep()` works as follows:

1. Save, turn the light off, then draw the sleep screen with a full refresh.
2. If charging, wait on the sleep screen without suspending.
3. Otherwise arm the clock alarm for the power-off deadline and suspend. Entering
   suspend takes several seconds, so it polls for a wake press or cover-open
   and aborts, which counts as a real wake.
4. On return, a power-button press (`PowerDown`) or cover-open event within about three seconds
   is a real wake. Anything else is spurious: suspend again, up to five
   times in a row, then wait 30 seconds and start over. Folio never wakes the
   screen on its own because suspend failed.
5. If the deadline has passed, draw "Powered off" and exit with code 44; the
   launcher runs `poweroff`.
6. On a real wake, ignore input for half a second, redraw, restore the light.
   `Pm` then ignores `Power` and `PowerHold` until the next `PowerDown`, so the
   release or hold of the waking press neither sleeps nor powers off.

Empty battery: `power::battery_empty` is true when `percent` is `Some(p)` with
`p <= BATTERY_EMPTY_PCT` (3) and the battery is not charging (an unreadable level
never counts). `App::run` checks once after the first screen is drawn and on
every `BATTERY_CHECK_TICKS`-th (60) `Tick` while awake, and `sleep()` checks every
time a suspend returns (any wake reason) before waiting for a real wake. A hit
calls `power_off_now` with the "Battery empty" screen and exits with code 44, as
the power-key hold does. No check runs during USB or Wi-Fi transfer; the first
tick after they end is due.

Experiment, off by default: if a file named `fast-suspend` exists in the state
directory (`/mnt/onboard/.adds/folio/` on the device) when Folio starts, the fixed
wait between writing `state-extended` and the first "mem" write is 300 ms
instead of 2000 ms (logged once as `hw: fast-suspend flag present, fixed wait 300
ms`). The existing "mem write ok after N tries, final try began X ms after the
first" log line shows the effect. The wake-press abort keeps polling during the
wait.

Power and cover events are ignored on the USB screens, because the user
partition may be unmounted, and on the Wi-Fi screens, so a session is never
cut short by sleep.

## USB transfer

`src/usb_flow.rs` is a state machine: Normal → Transfer → Normal, with a
failure screen on either side. Only the USB menu button starts a transfer:
with a host connected (`host_connected()`) it starts at once, without one it
shows the no-cable Prompt ("Try anyway" / "Back"). Plugging a cable in does
nothing, awake or asleep (a plug never wakes the device). Starting a transfer
drops every view first so no file on the partition is open, then runs `usb-enable.sh`. The
transfer screen tells the user to eject on the computer; its Disconnect button
opens `ConfirmView` ("Disconnect without ejecting?": Back / Disconnect anyway),
`Mode::Confirm`, which is still a transfer for eject and unplug detection, sleep
and the ignored power button. Leaving
runs `usb-disable.sh`, reloads settings and state, and rescans the library.

Host detection (`is_host` in `src/usb.rs`): a `power_supply/usb/online` file
decides when it exists. The Clara BW has none, so a computer is `USB=1` in
`/sys/class/extcon/extcon0/state` or `charger_type` `SDP`/`CDP` in
`/sys/class/power_supply/bd71827_bat`; with neither file readable, any
external power counts. Measured: Mac `charger_type=SDP extcon=USB=1,USB_HOST=0`
(`charger_type` can read `NONE` briefly while extcon is already right); wall
charger `charger_type=DCP extcon=USB=0,USB_HOST=0`; unplugged
`charger_type=NONE extcon=USB=0,USB_HOST=0`. Leaving transfer mode on unplug
uses `power_present()` (battery status not `Discharging`), not host detection.

After a transfer, `new_build_present` compares the running program and
scripts with the copies on the partition. If they differ, Folio exits with
code 43 and the launcher starts the new build.

## Library menu

`menu::library_buttons(wifi)` is the one list behind both drawing and taps:
Aa Text, USB, Wi-Fi (only if `Wifi::available()`, i.e. `wifi-enable.sh` sits
next to the binary). `Layout::buttons` and the tap mapping in `LibraryView`
derive from it, so the row can be two or three buttons wide. Neither menu has
a button to exit or power off.

The reader menu is two panels: a top navigation panel (the four buttons, then
title, status, chapter line and a heavy rule) and a bottom light panel flush
with the screen bottom. The page text stays visible between them; a tap there
closes the menu. The library menu is one top panel that carries the same light
rows. `menu::LightRows` is the one geometry of those rows (backlight key and
On/Off text, light, warmth when the hardware has it) behind drawing and hit
testing in both places; `menu::Layout` is the top panel and `menu::LightPanel`
the bottom one. Each control's hit box is the full row height, 130 px wide at
its key's edge.

The `backlight` setting (`settings.tsv`, `1` or `0`) switches the frontlight
without losing the light and warmth values: the hardware gets
`Settings::effective_light()`, which is 0 with the backlight off. Stepping the
light with it off switches it on. The rising level bars (`Ctx::level_bar`) are
solid when the backlight is on and dotted when it is off. The key icons are
vector shapes rasterised with 4x4 supersampling (`src/icons.rs`); corners use
`Canvas::round_rect_outline` and `round_rect_fill` with `ui::RADIUS` (6 px).

## Wi-Fi transfer

`src/wifi_flow.rs` is a smaller state machine on `App` (`Off`, `On`, `Fail`).
Opening it shows "Connecting", runs `wifi-enable.sh` (join the saved network,
print the IPv4 address as the last line of stdout), starts the server and shows
`WifiView` with the address. **Done** shows "Finishing up", stops the server,
runs `wifi-disable.sh` and reloads the library like the end of a USB transfer.
A failure at either end shows `FailView`; Back returns to the library.

`src/wifi_server.rs` is an accept thread plus one thread per connection (at most 8 alive, so a
silent browser socket blocks nobody) with `std::net` only. Routes: `GET /` (the page), `GET /api/books` (JSON list),
`GET /api/books/<path>` (download), `PUT /api/books/<name>[?replace=1]`
(upload), `DELETE /api/books/<path>`. An upload goes to a dot-file
`.<name>.part`, which the library scan skips, is checked for the `PK` zip
signature, and is renamed into place. Starting the server deletes leftover
`.*.epub.part` files in the library root.

Safety rules:

- Session only. The server and the radio exist from "Connecting" to "Finishing
  up" and nowhere else. The device does not sleep while it runs and ignores the
  power button and cover; no USB prompt replaces the screen.
- Same network, no authentication. Anyone who can reach the address can add,
  fetch and delete books.
- Path rules (a pure, unit-tested function): percent-decode, then reject empty,
  `.` and `..` components, any component starting with `.`, backslashes, NUL
  and control characters. The last component must end in `.epub` and not in
  `.kepub.epub`. An upload is exactly one component. Download and delete need
  a regular file, with no symlink on the way.
- The `Host` header must be an IP address or `localhost` (DNS-rebinding
  guard). No CORS headers are sent and `OPTIONS` gets 405, so other sites'
  pages cannot upload or delete.
- 10 minutes without a request ends the session.
- The release build aborts on panic, so the server never indexes, unwraps or
  does unchecked arithmetic on request data; any I/O error ends that request.

`folio --serve` runs the server alone on the host for development.

## Boot health

When Folio is started at boot, the boot gate counts attempts in
`boot-count`. Folio resets the count to zero once the run looks healthy: 20
seconds, 20 ticks or 3 input events, whichever comes first. Two unhealthy
boots in a row make the gate start Kobo's software instead.
