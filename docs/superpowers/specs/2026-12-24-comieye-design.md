# comieye design

Status: reviewed by the owner on 2026-12-24. Their changes are included.

## Goal

A comic reader and library for one person, in the style of YACReader and Comix.
It holds 100,000 books, turns pages as fast as a held key asks, and shows books scanned at
different brightness in a similar way. The same screens work on the desktop and in a browser.

Done means every item under [Acceptance](#acceptance) has been checked on the owner's desktop.

## Requirements from the owner

- Library of about 100,000 books. Added and edited files are picked up.
- Substring search with several terms combined by AND.
- A local UI and a web UI.
- Automatic brightness correction, on by default for every book, with per-book overrides.
- Reading statistics. The last position is always stored. Whether a book opens there or at the
  start is a global default that each book can override.
- Holding Space goes through 100 to 200 pages without waiting. The web UI is as fast as is practical.
- PDF is handled like an archive. Pages made of embedded images are required, text pages are welcome.
- No permanently running daemon. Separate processes while in use are fine.
- Fit to width, height, both, or original size, and a flag that allows enlarging.
- ZIP, RAR and 7z archives, with PNG, JPEG and WebP images.
- Speed over visual effects.
- A two-page spread that can be switched on and off. While it is on, each turn moves by one spread.
- Books can be moved to the trash from the library. comieye changes book files in no other way.
- On the desktop, a menu in the library runs other local commands on the chosen book.

## Assumptions

- One user. Linux with Wayland is the main desktop.
- Books are on a local disk. A NAS works, but no speed is promised for it.
- Right-to-left is the default direction, with a per-book setting for left-to-right.
- Tag editing and downloading metadata are not in the first version.
- Colour pages are left out of the automatic levels unless `color_pages` is turned on.

## Architecture

| Part | Job |
|---|---|
| `crates/core` | Books, images, brightness, library, search, history. No HTTP and no UI |
| `crates/comieye` | The program: HTTP API, page delivery, command line |
| `ui/` | The only UI, in TypeScript. Used by Electron and by browsers |
| `electron/` | Thin shell: starts the program, opens a window, handles full screen |

### Processes

- **Desktop:** Electron starts `comieye` as a child, on a loopback port with a random token for that launch.
  The child exits when its pipe to Electron closes, so a crash leaves nothing running.
- **Web:** the owner runs `comieye serve`. It exits after 30 idle minutes (configurable).
  A systemd socket unit is an optional extra that starts it on first access.
- **Scan:** a separate short-lived process, so its memory is returned when it ends. A file lock allows one at a time.
- Several processes may share the database. It is SQLite in WAL mode and must be on a local disk.

### Why Electron

Measured on the owner's desktop: 3840x2160, Intel UHD 770, Wayland at about 110% scale, 200 synthetic pages,
one page every 20 ms, median of 3 runs.

| | pages/s | longest wait | first page | CPU | memory |
|---|---|---|---|---|---|
| Electron 45, JPEG | 49.9 | 50 ms | 168 ms | 15.9 s | 751 MB |
| GPUI 0.3.0 | 48.0 | 35 ms | 57 ms | 7.8 s | 434 MB |
| Tauri 2, XWayland | 37.8 | 128 ms | 175 ms | 20.0 s | 929 MB |

A real 123-page book gave 49.8 pages/s in Electron with a longest wait of 34 ms.
The raw results are `compare*.jsonl` in [the spike evidence](../../plans/evidence/spike/README.md). Portrait orientation has not been measured for Electron.

Tauri on native Wayland was slower still, because GTK3 only draws at whole-number scales.
GPUI is lighter and shows the first page sooner, but needs a second UI beside the web one.
`core` stays free of UI code so that a GPUI reader can be added later.

## Books and pages

A book is an ordered list of pages, whatever its container. Each source gives the page list and the bytes
or pixels of one page.

| Source | Reading |
|---|---|
| ZIP/CBZ, folder of images | Any page directly |
| RAR/CBR, 7z | Directly when not solid. Solid archives are unpacked in order to a temporary folder on opening |
| PDF | The embedded image when a page is one full-page image. Otherwise rendered with PDFium at screen size |

- Pages sort in natural order, so `2.jpg` comes before `10.jpg`.
- The image type is decided by content, not by file extension.
- A broken page shows an error in its place. The other pages still open.
- Limits on unpacked size and pixel count stop malformed files from using up memory or disk.
- Library candidates (`zip`, `unrar`, `sevenz-rust2`, `pdfium-render`) are confirmed when that source is built.

## Showing pages

1. The core decodes a page, scales it to its size on screen, corrects brightness and encodes a JPEG.
2. The UI requests pages ahead in the reading direction, decodes them, and swaps one image on each turn.
3. The page being shown always comes first. A jump or a change of direction cancels work no longer needed.

- **Held key:** the app sets the pace itself, 50 pages/s by default and adjustable. It ignores the system's key repeat.
- **Late pages:** the current page stays until the next one is ready. Key presses are still accepted meanwhile.
- **Resizing or rotating the screen:** pages are prepared again at the new size, starting with the one shown.
- **Slow networks:** the web UI lowers size and quality from measured transfer speed.
- **Memory:** prepared pages have a configurable limit. They are not cached on disk, because preparing them is fast.

### Size on screen

- Four modes: fit width, fit height, fit both, original size.
- `allow_upscale` is separate. When off, a fit mode never enlarges a page beyond its original size.
- Original size means one image pixel per screen pixel, also on scaled desktops. Electron reported 3841x2162 on a
  3840x2160 screen, so this is checked with a one-pixel test pattern in step 2.
- When a page is larger than the window, a press of Space scrolls, and turns the page at the end.
  Holding it for 300 ms or longer starts continuous turning.

### Two-page spread

- A key and a button switch it. The global default is off, and each book can override it.
- Turning moves by one spread, normally two pages. The right-hand page comes first in a right-to-left book.
- These are shown alone: the first page (the cover), any page wider than it is tall, and a last page without a partner.
- A second key shifts the pairing by one page, for books whose spreads are off by one. The shift is stored per book.
- The fit modes treat the two pages as one image, with no gap between them.
- The core works out the list of spreads from the page sizes, so every UI pairs pages alike.
  Page sizes are read from the image headers.
- The stored position is a page, not a spread. Switching modes keeps that page on screen.
- The held-key pace counts pages, so 50 pages/s means 25 spreads/s.

### Input

- Keyboard and mouse wheel on the desktop. On touch screens, tap the left or right side, or swipe.
- Both follow the reading direction of the book.

## Brightness

The aim is similar paper white and ink black across books.

1. Sample 8 pages spread over the book and take a brightness histogram of each.
2. Skip colour pages, pages with little contrast, and nearly blank or black pages.
3. Black is the most common dark value and white the most common bright value. The book uses the medians.
4. Map them to the target values, then apply gamma, brightness, contrast, saturation and sharpness.
5. The value used for a page is `book + page_adapt * (page - book)`. Skipped pages use the book's value.

Colour pages get only the manual settings, unless `color_pages` is on.
The sampling runs when a book is first opened and the result is stored. The library scan does not do it:
sampling 100,000 books would mean reading more than a terabyte.

Settings are looked up per value: the book's own setting first, then the global one.

```toml
[enhance]
enabled = true
auto_level = true
target_white = 255
target_black = 0
page_adapt = 0.3      # 0 = same for the whole book, 1 = each page on its own
color_pages = false   # also level colour pages
gamma = 1.0
brightness = 1.0
contrast = 1.0
saturation = 1.0
sharpness = 1.0

[view]
fit = "both"          # width, height, both, original
allow_upscale = false
spread = false
direction = "rtl"

[reading]
open_at = "resume"    # or "start"
pages_per_second = 50

[library]
allow_delete_from_web = false

[[commands]]
name = "Open folder"
run = ["xdg-open", "{dir}"]
```

The default targets are a starting point, to be tuned on real books.

## Library

- A scan compares path, size and modification time, and analyses only new or changed books.
  It runs at startup and on request. While comieye runs, file watching picks up changes.
- For a new or changed book the scan reads the page list, `ComicInfo.xml` if there is one, and the first page for the thumbnail.
- **Edited in place:** same path, so history and settings stay. Thumbnail, page list and brightness are redone.
- **Moved or renamed:** matched by size and a hash of the first and last 64 KB. If more than one book matches, none is assumed.
- **Missing:** marked as missing and hidden, with history kept. If a library folder itself cannot be read,
  nothing in it is marked, so an unmounted disk does no harm.
- **Renamed and edited between two scans:** treated as a new book. Its old history stays with the missing entry.
- Thumbnails are made in the background at low priority. The list is usable before they are complete.
- The list loads only the rows in view, and sorts by name, date added, last read and size. It can also be browsed by folder.
- The database carries a version number. A copy is saved before each upgrade, because history cannot be rebuilt.

### Moving a book to the trash

- The library menu moves a book to the system trash after a confirmation that names the file.
  For a book that is a folder of images, the whole folder is moved.
- If the trash cannot be used, for example on some network drives, comieye reports it and leaves the file alone.
  It never deletes permanently.
- History is kept. A book restored from the trash to the same place gets it back at the next scan.
- It works from the desktop. In a browser it is off unless `allow_delete_from_web` is on.

### Running other commands

- Each `[[commands]]` entry in the settings file adds one item to the library menu of a book.
- `{path}` is the book, `{dir}` its folder and `{title}` its title. Each is passed as one argument.
  No shell is involved, so spaces and symbols in file names are safe.
- The command runs on its own and continues after comieye closes. If it cannot start, comieye shows the error.
- Only the desktop window can run commands. The server refuses requests from browsers, and commands can be
  defined only in the settings file, not through the API.

### Opening a book in another program

- "Open with…" in the library menu shows the program chooser of the desktop. Only the desktop window has it.

### Search

- Space means AND. Each term matches anywhere in the path, or in the title, series, author or tags from `ComicInfo.xml`.
- `"two words"` is one term, and `-term` excludes.
- Text is compared after Unicode NFKC normalisation and lower-casing, so full and half width match.
- It scans a text column. SQLite's trigram index found nothing for two-character terms, which are common in Japanese.
  A scan of 100,000 synthetic rows took 19 to 26 ms in a one-off test on 2026-12-24 (SQLite 3.46.1).

## History

- Each reading session stores the start, the active time and the pages read.
- A page counts as read after one second on screen, so pages passed with a held key do not count.
- A book counts as finished when its last page has been read.
- The last position is always stored. `open_at` decides whether it is used.
- One screen shows recently read books and totals per month. Each book shows its own sessions and times finished.

## Web access

- `comieye serve` listens on loopback unless an address is configured. Any other address requires a password.
- The API takes book ids, never file paths.
- Traffic is plain HTTP. Use outside a home network needs a VPN or an HTTPS proxy.

## Acceptance

Speed is measured on the owner's desktop at 3840x2160, in landscape and portrait, with the brightness correction on.

| Item | Pass |
|---|---|
| Held key, 200 JPEG pages in ZIP, desktop | 4.4 s or less (45 pages/s), longest wait 70 ms or less |
| Held key, same book, Chromium on another machine in the LAN | 7 s or less |
| Opening a ZIP book already in the library, click to first page | 300 ms or less |
| Search in 100,000 books | 100 ms or less in the API |
| Scan of 100,000 unchanged books on a local disk | 10 s or less |
| Two real books scanned at different brightness | The owner judges them similar |
| Memory while reading, all processes | 1.0 GB or less |
| Desktop window closed or killed | No comieye process left after 5 s |
| Added, edited, renamed and deleted files | Shown after the next scan, with history kept as described under Library |
| `open_at` and brightness set for one book | Override the global value for that book only |
| Held key, same 200 pages as spreads, desktop | 4.4 s or less, longest wait 100 ms or less |
| Spread on and off, cover, wide pages, shifted pairing | Pages pair as described. The current page stays on screen |
| Move to trash | The book is in the system trash and can be restored with its history |
| A command on a book with spaces, quotes and Japanese in its name | The command receives the exact path. A browser cannot start it |
| The four fit modes, with and without `allow_upscale` | The size on screen matches the description |
| RAR, 7z and PDF books | Open, turn, search and keep history like a ZIP |
| Phone browser | Find a book, read it and turn pages by touch |

First import has no limit yet. It is measured on 100 real books and the estimate for 100,000 is shown to the owner
before a full import. RAR, 7z, WebP and PDF speeds are also measured first and given limits afterwards.

## Testing

- `core` is tested with small generated books for every container and image type, including broken ones.
- Spread pairing is tested as a pure function: covers, wide pages, odd counts, shift, both directions.
- Scan tests cover add, edit, rename, delete, and an unmounted folder.
- The UI is tested in Chromium against the real program.
- The benchmark of the spike becomes `bench/` and runs with one command.

## Order of work

1. Repository, checks, generated test books, benchmark.
2. ZIP and folders with JPEG, PNG and WebP, through the HTTP API to the reader in Electron, with single pages and spreads. It uses a fixed brightness
   table, which costs the same per page as the real one. **The held-key and memory limits are checked here.**
3. Database, scan process and settings lookup, in one change. Later steps share these.
4. Independent of each other, in parallel:
   - RAR, 7z and PDF
   - brightness
   - library list, search and thumbnails
   - history, open position and per-book settings
   - trash and commands, once the library list exists
5. Web access: password, idle exit, touch, slow networks.

If step 2 misses its limits after two rounds of tuning, the choice of Electron is looked at again. Work that does not
depend on it continues, as described in `docs/autonomous-run.md`.
The spike was deleted after step 2 passed.
