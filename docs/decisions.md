# Decisions and limits

What the [design](design.md) left open, and what comieye cannot do.

## Known limits

- **Solid 7z books are slower than a held key while they unpack.** Pages arrive at about 25 per second, and a held key asks
  for 50. For 200 pages this lasts about 8 seconds, at each opening. Such data can only be unpacked from the start, on one
  processor core. Keeping unpacked books between openings would help, but costs disk space.
- **"Move to trash" on a RAR book in several volumes** moves all of them, and each has its own entry in the trash. Restore them all.
  When the names inside the archive are encrypted, only the first volume moves, because the others cannot be recognised.
- **PDF files are opened by PDFium inside comieye**, which reads the number and sizes of the pages without a limit on memory or time.
  Pages are drawn in a process of their own, `comieye-pdf`, with limits: `MEMORY`, `LONGEST` and `AT_ONCE` in
  `crates/core/src/book/pdf/drawer.rs`.
- **On macOS the memory limit for drawing a PDF page can be passed for a moment.** The system refuses the limit that Linux
  has, so `comieye-pdf` looks at its own memory every 2 ms and ends when it is over: `limit_memory` in
  `crates/core/src/os/macos.rs`.
- **A `.dmg` for macOS that you build yourself is signed without a Developer ID and not checked by Apple.** macOS blocks the first
  start of a download, and may ask again for access to folders after an update. `electron/entitlements.plist` lets the programs
  load libraries of other teams, because this signature names no team and PDFium would be refused. The app in the releases has
  a Developer ID and does without that: `contrib/package/sign-macos.sh`.
- **The installer for Windows is not signed**, so Windows can warn before it starts.
- **On Windows, thumbnails are made with a low priority for the processor, but not for the disk.** The mode of Windows that
  has both leaves a program only 32 MiB of memory: `lower_priority` in `crates/comieye/src/os/windows.rs`.
- **On Windows, `web.db` has no permissions of its own.** The folder `%LOCALAPPDATA%` keeps other users out. A folder that you
  choose with `COMIEYE_DATA` may not.
- **On Windows, `comieye serve` cannot start on demand**, because that needs systemd. Start it yourself.
- **PDF images with an unusual colour profile** are drawn at about 20 pages per second, so a held key shows waits.
- **Fit width with enlarging uses more than 1 GB** at 3840x2160 while a key is held: 1272 MB for 200 pages in one run.
  `prepared_mb = 128` lowers it to 1126 MB and makes turning slower.
- **A scan of 100,000 unchanged books may take longer than the 10 s in the design.** At the speed measured on the
  desktop (2026-12-24, state of the file cache not recorded), 100,000 would take about 14 s.
- **`comieye serve` speaks plain HTTP.** Others in the same network could read the password and what you read.
  The program and the login page say so. [web.md](web.md#https-through-a-proxy) describes HTTPS through a proxy.
- **`comieye serve` does not limit the number of open connections without a login.** Keep the port inside your home network.
- **The trash does not follow `COMIEYE_DATA`.** Set `XDG_DATA_HOME` as well for trials, also on macOS and Windows.

## RAR

RAR books are read with the crate `rars` (Apache-2.0). The format itself is not restricted, but the licence of the UnRAR source
is: it forbids using the source to develop a RAR packer, so it is not a free-software licence. comieye uses none of it.

- With 8 threads and compressed RAR books of 40 pages, preparing pages for 3840x2160 gave 143 pages/s for RAR4 and 146 for RAR5
  (middle of 3 runs, 2026-12-24). UnRAR gave 83 and 120, because it can do one thing at a time in a process.
- Archives with a dictionary of more than 1 GiB are refused. RAR itself uses 32 MB unless told otherwise.

## Trash

The crate `trash` is not used. When the folder of a book is read-only, it copies the book to the home trash and deletes the pages
from the drive. comieye does one rename instead, so it can neither copy, delete nor overwrite a book.

On macOS the system moves the book (`trashItemAtURL`), so that Finder shows it. In a trial on macOS 27.2, books on the internal
drive, on APFS and on ExFAT stayed on their drive, and a book in a read-only folder was refused.

On Windows the shell moves the book (`IFileOperation`), so that the Explorer shows it. By itself, the shell deletes for good what
the Recycle Bin does not take, such as books on a network drive or larger than the bin. comieye refuses those: `largest` and
`PreDeleteItem` in `crates/core/src/trash/recycle_bin.rs`. The size of the bin is in the registry, in a place that Microsoft does
not document. If that changes, the shell still has to ask the user before it deletes a book for good (`FOF_WANTNUKEWARNING`).

## Choices

| Choice | Why | Where to change it |
|---|---|---|
| Library folders are `[library] roots = ["/path"]` in `~/.config/comieye/settings.toml` | The design names no place for them | `crates/core/src/settings.rs` |
| An empty library folder counts as an unmounted disk, so nothing is marked as missing | The folder of an unmounted disk is usually there and empty | `scan()` in `crates/core/src/scan/mod.rs` |
| WebP is decoded with libwebp, written in C | The Rust decoder gave 44 pages/s, below the 45 of the held key. libwebp gives 78 | `webp()` in `crates/core/src/image/decode.rs` |
| Pages of a spread get the same height. Without enlarging, the smaller page sets it | Pages scanned at different sizes line up | `layout()` in `crates/core/src/image/layout.rs` |
| Images are never larger than 16384 pixels on a side, also in original size | Common graphics chips cannot draw more | `MAX_SIDE` in the same file |
| Shift leaves the first two pages alone, then pairs 3-4, 5-6 | The design says the cover is always alone | `units()` in `crates/core/src/units.rs` |
| The held key starts after 300 ms, and the 4.4 s limit is counted from then | Including the press, 200 pages took 4.25 s, which also passes | `HOLD_MS` in `ui/src/reader/reader.ts` |
| The screens are in English, French, German, Japanese, Korean, Spanish, Simplified and Traditional Chinese. Output of commands, reasons for a failed start and details from the system are in English only | The screens are what is used every day | `ui/src/i18n.ts`, `ui/src/languages` |
| At most 8 GiB are unpacked from one solid archive. Later pages show an error | Protects the disk from a damaged or hostile file | `MAX_UNPACKED_BYTES` in `crates/core/src/book/archive.rs` |
| `ComicInfo.xml` deep inside a solid archive (after 32 MiB) is not read | Otherwise a scan would unpack whole books | `MAX_FOR_INFO` in the same file |
| Later parts of a RAR set are not listed as books | The first part opens the whole book | `open` in `crates/core/src/book/rar.rs` |
| Active reading time stops 3 minutes after the last input | Otherwise a book left open counts for hours | `IDLE_MS` in `ui/src/reader/tally.ts` |
| A page turned after 30 minutes without input starts a new session | A book left open overnight would count on the wrong day | `BREAK_MS` in `ui/src/reader/session.ts` |
| A page counts once per session. Pages passed with a held key do not count | The numbers mean pages read | `ui/src/reader/tally.ts` |
| Sessions with no page read and under 10 seconds are not kept, only the position | They would fill the history | `SHORTEST_MS` in `crates/core/src/history.rs` |
| A finished book that was left on its last page opens at its first page | Resuming at the end helps nobody | `resume_page` in the same file |
| A session counts in the month it started | One session is not split | `totals` in the same file |
| Closing the desktop window hides it at once and ends the program half a second later | Closing right after a turn lost the position in 3 of 124 runs, and in 0 of 124 now | `electron/main.js` |
| Yellowed paper counts as grey. It gets brighter but stays yellowish | Only clearly coloured pages are treated as colour pages. `saturation = 0` removes the tint | `COLOURED` in `crates/core/src/levels.rs` |
| Pages with little contrast use the levels of the book | Blank and black pages say nothing about paper and ink | `MIN_CONTRAST` in the same file |
| `comieye page` uses the global brightness values | It does not open the database | `crates/comieye/src/page.rs` |
| A folder also lists the books in its subfolders, and a search stays inside the folder | Finds more with fewer clicks | `IN_FOLDER` in `crates/core/src/search.rs` |
| Books never read come last when sorted by last read, in both directions | They have no date | `matching` in the same file |
| The order of the library is remembered, separately for the desktop window and each browser. Folder and search are forgotten when the window closes | A phone can show another order than the desktop | `ui/src/library/order.ts`, `kept` in `ui/src/library/library.ts` |
| Books that cannot be read are listed with their error | You see which files are damaged | `LISTED` in `crates/core/src/search.rs` |
| Drives that cannot rename without replacing are refused, probably some network drives | Otherwise a file in the trash could be overwritten | `rename` in `crates/core/src/trash/mod.rs` |
| When a book is a link, only the link goes to the trash | What it leads to may be used elsewhere | `without_links` in the same file |
| `{dir}` of a book that is a folder means the folder around it | The same as for a file | `start` in `crates/comieye/src/commands.rs` |
| PDF pages that are one image give that image without PDFium, read by code of our own | PDFium does one thing at a time and would reach only about 30 pages/s | `image` in `crates/core/src/book/pdf.rs` |
| Text pages of a PDF count as 150 dots per inch in original size | PDF text has no pixels | `DOTS_PER_INCH` in the same file |
| History follows a book by its content, also when its old folder is not mounted at the moment | Moving a library to another folder or disk keeps the history. The cost: a copy added while the disk is away takes the history over | `absent` in `crates/core/src/scan/mod.rs` |
| When a library folder is replaced by its parent in the settings, all its books are read again and keep their history | Scans are fast, and taking over the old values needs code of its own | `scan()` in `crates/core/src/scan/mod.rs` |
| When a book with history is renamed over another one, it keeps its own history, and the replaced book counts as missing | The content shows which book it is. A file without history that replaces a book counts as an edit | `find` and `store` in `crates/core/src/scan/moves.rs` |
| Books that failed because of the disk, a PDFium that is missing or does not load, or a missing part of a RAR set are read again at every scan | They would stay unreadable for ever | `is_temporary` in `crates/core/src/error.rs` |
| After a failed request the reader tries again after 0.5 s, then waits twice as long each time. A tap tries at once | A forgotten tab does not keep `comieye serve` running | `ui/src/reader/retry.ts` |
| Changing the window size keeps the place within a tall page. Changing the fit mode starts at its top | The design does not say | `#keepPlace` in `ui/src/reader/reader.ts` |
| Full screen belongs to the reader. Going back to the library returns to the window, and its keys do nothing in the library of the desktop window | A window by default, and full screen for reading | `leaveFullScreen` in `ui/src/reader/reader.ts` |
| Thumbnails of the desktop (`~/.cache/thumbnails`) are not used | They exist only for books that a file manager has shown, are often smaller than ours, and would save only a little time, once | `draw` in `crates/core/src/thumbs.rs` |
| "Settings" in the library changes the settings file, one value at a time. Comments and all other values in the file stay | The file remains the only place for settings | `store` in `crates/core/src/settings.rs` |
| `comieye serve` prints a QR code of its address only in a terminal, and only when the address is not a loopback one | A phone cannot open a loopback address, and a log cannot be scanned. The code never holds the password | `qr_code` in `crates/comieye/src/serve.rs` |
| Only the desktop window can see and change the settings | They name folders of this computer and say what browsers may do | `only_desktop` in `crates/comieye/src/api/settings.rs` |
| The settings screen shows commands but cannot change them | The design says so: a command runs any program | `SCREEN_SECTIONS` in `crates/core/src/settings.rs` |
| A key does one thing in the reader. Giving it another action in "Settings" takes it away from the first | Otherwise one of the two would silently do nothing | `assign` in `ui/src/settings/keys.ts` |
| Only the keys of the reader can be changed, not those of the library (`/`, arrows, Enter) | It was asked for while trying the reader | `ACTIONS` in `ui/src/reader/keys.ts` |
| The button and the settings section are called "Image adjustments", not "Brightness". The switch for all of it is "Adjust images" | "Brightness" is too narrow: contrast, saturation and sharpness are there too | `ui/src/reader/adjust-panel.ts`, `ui/src/settings/settings.ts`, `ui/src/controls.ts` |
| Pages and thumbnails are sent as JPEG, not WebP | Measured on 2026-12-24 with 16 generated pages of 1495x2160: JPEG takes 19 ms to encode and 9 ms to decode at 1200 KB, the fastest WebP setting 102 ms and 50 ms at 880 KB. For thumbnails WebP would save about 5 to 30% | `encode` in `crates/core/src/image/render.rs` |
| Thumbnails are in SQLite, not in files | The image and the stamp of its book are stored together, one query tells which covers in view exist, and there are no 100,000 small files. The speed was not compared | `crates/core/src/thumbs.rs` |
| Rotating (`r`) turns what is on screen, a spread as one, and is forgotten when the book is closed | It was asked for without storing it. The server draws it, so the page fits the window and stays sharp | `turn` in `crates/core/src/image/render.rs`, `rotate` in `ui/src/reader/reader.ts` |
| "Open with…" in the menu of a book shows the program chooser of the desktop, only in the desktop window | It uses `xdg-desktop-portal`, which works on every desktop. macOS has no such window, so a script shows the programs that know the format, and "Other…" shows all. Windows has a window of its own. The chosen program gets the real file and can change it | `crates/comieye/src/portal.rs`, `portal_mac.rs`, `portal_windows.rs` |
| The window opens in its last size, maximized or not. The position is left to the desktop, and closing in full screen does not bring full screen back | Wayland does not let a program place its window | `storeSize` in `electron/main.js` |
| The speed checks still run in full screen, with the option `--fullscreen` | The results stay comparable with the recorded ones | `bench/run.js`, `electron/main.js` |
