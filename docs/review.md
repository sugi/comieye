# For the owner to review

Most important first. Each entry says what was decided, why, how to undo it and how to check it.

## Checklist

Nobody but you can do these. Start with `./trial.sh`, which uses generated books only. The numbers lead to the details below.

- [x] Look around in `./trial.sh`: mostly good on 2026-12-24. The owner wanted other keys, which "Settings" can now change
- [ ] Try it with real books
- [x] Portrait screen: passed on 2026-12-24 (1)
- [x] Even lines in the one-pixel pattern: passed on 2026-12-24 (1)
- [x] Estimate for the first import (2)
- [ ] Two real books with different paper and ink look alike (5)
- [ ] Trash and one command on the real desktop (7)
- [ ] Phone: run `./trial.sh password`, then `./trial.sh serve --address 0.0.0.0:8424`. Log in, find a book, read it (9)
- [ ] Another computer in the LAN: open the same address in Chromium, hold Space through a book of 200 pages and stop the time. Limit: 7 s (9)
- [ ] Read the table of choices (11)

## 1. Sharp lines in original size

- **Checked by the owner:** `./run.sh testbooks/out/set/pixel-pattern.zip` looks right.
- **Speed on your screen is verified in both directions**, 5 runs each. Longest medians: 3.95 s for 200 pages, a wait of 35 ms, and
  53 ms as spreads. Memory at most 870 MB in a single run. See [evidence/m3](plans/evidence/m3/README.md).
- **Unverified:** the book with 2400x3467 pages in portrait on the real screen. It passed in landscape there, and in portrait without a window.

## 2. Time for the first import

- **Measured by the owner** with `scan --print-estimate` on a real library.
  100,000 books would take 0.7 and 7.6 minutes. This assumes 4 books at a time with no loss.
- **Checked by the owner:** Some of the RAR and 7z books there cannot be read, almost all because the files themselves are bad.
  The same command names each of them with the reason, and after an import the library lists them with their error.
- **Also to do:** a scan with a cold file cache. As root, run `sync; echo 3 > /proc/sys/vm/drop_caches`, then time `./run.sh scan`.

## 3. Solid 7z books are slower than a held key while they unpack

- **Accepted by the owner** on 2026-12-24. A few real RAR and 7z books are solid.
- **What:** pages of a solid 7z book arrive at about 25 per second, and a held key asks for 50. This lasts about 8 seconds
  for 200 pages, at each opening. Turning pages one by one is not affected.
- **Why:** 7z data of this kind can only be unpacked from the start, on one processor core.
- **Possible change:** keep unpacked books between openings. That costs disk space.
- **Close to the limit:** compressed RAR5 books prepare 51 pages per second, because the UnRAR library can do one thing at a time.
- Numbers: 200 pages with a held key take 7.9 s, and 3.9 s in other RAR and 7z books ([evidence/m3](plans/evidence/m3/README.md)).
- **Unverified:** archives made by WinRAR or 7-Zip.
- **RAR books in several volumes** had two faults, both fixed on 2026-12-24. The crate `unrar` read past the end of a name, which could
  end comieye. And in archives that are not solid, pages after one that spans two volumes were the wrong ones or could not be read.
  Tested with generated volumes. Books that were scanned before keep their page list, which was right.
- **Open:** "Move to trash" on such a book moves only the first volume. The other volumes stay in the folder and are not listed.

## 4. The licence of UnRAR

- **What:** RAR books are read with the UnRAR source code, as the design names it. Its licence lets you use and share it,
  but not to build a RAR packer, so it is not a free-software licence.
- **To decide:** only if you want to publish comieye. The crate `rars` (Apache-2.0) could replace it. It is not tested as a reader here.

## 5. Brightness on your real scans

- **What:** all limits were set with generated pages. Four copies of the same pages with different paper and ink all end at
  white 255 and black 0. See [tones.png](plans/evidence/p9/tones.png): before in the upper row, after in the lower row.
- **To do:** open two real books that look different and compare them. Press `a` ("Image adjustments") to change the values for one book.
  The global values are in `[enhance]` of the settings file. Say if pure white and pure black are too strong for you.
- **Unverified:** real scans.

## 6. The library list

- **To do:** look at the list with your own books, and say what you want to see differently.
  [Landscape](plans/evidence/p10/library-landscape.png), [portrait](plans/evidence/p10/folder-search-portrait.png),
  [phone](plans/evidence/p10/library-phone.png).
- **Disk space:** covers of generated pages take about 41 KB each. That would be about 4 GB for 100,000 books.
  Smaller covers need a change of `SIZE` or `QUALITY` in `crates/core/src/thumbs.rs`.
- **Unverified:** covers of real books, a real Japanese input method, a real phone.

## 7. The trash on your real desktop

- **To do:** move one book that you can spare to the trash with the "⋯" menu, and restore it from your file manager. Then press "Scan now".
  Its history should be back.
- **What was tried:** generated books in a closed-off environment with several drives, never your trash.
  See [checks.txt](plans/evidence/p12/checks.txt).
- **Change from the plan:** the `trash` crate is not used. When the folder of a book is read-only, it copies the book to the
  home trash and deletes the pages from the drive. comieye does one rename instead, so it can neither copy, delete nor overwrite a book.
  To undo, replace `Trash::take` in `crates/core/src/trash.rs`.
- **Also to do:** if you add `[[commands]]`, start one from the desktop window. After editing the file, open "Settings" once or restart comieye.
- **Trials:** `COMIEYE_DATA` does not move the trash. Set `XDG_DATA_HOME` as well.

## 8. PDF files from sources you do not trust

- **What:** PDF pages that are not one plain image are drawn by PDFium, a C++ library. Since 2026-12-24 it draws in a process
  of its own, `comieye-pdf`, with at most 1 GB of memory besides the page and 20 seconds. At most four draw at once for the reader,
  and four for the thumbnails.
  A page that needs more shows an error, and comieye goes on.
- **Cost:** text pages come at 172 instead of 208 pages per second in landscape, and 91 instead of 107 in portrait (without a
  window, 8 threads, middle of 3 runs). The held key asks for 50. Pages that are one image do not need PDFium.
- **Still in comieye itself, without a limit:** PDFium opens the file there and tells the number and sizes of the pages.
  No file is known that does harm with this, but it was not searched for.
- **To change:** `MEMORY`, `LONGEST` and `AT_ONCE` in `crates/core/src/book/pdf/drawer.rs`.
- PDFium is downloaded by `scripts/fetch-pdfium.sh` with a fixed version and checksum, for Linux on x86-64 only.
- PDF images with an unusual colour profile are drawn at about 20 pages per second, so a held key shows waits there.
- **Unverified:** real PDF books, and text in Japanese fonts that are not inside the file.
- Numbers: [evidence/p8](plans/evidence/p8/README.md).

## 9. Reading on your phone

- **To do:** follow [web.md](web.md) up to step 4, open a book on the phone, then tap, swipe, and hold the phone in both directions.
- **Choices to confirm:** port 8424, a login that ends 90 days after its last use, the end of the program after 30 minutes without use,
  and no password when only this computer can connect. The first and third are settings. The login time is `LOGIN_ENDS_MS` in `crates/comieye/src/auth.rs`.
- **Known limit:** the number of open connections without a login is not limited, so keep the port inside your home network.
- **On a slow network** pages come with fewer pixels while you turn quickly, and the page you stop at becomes sharp.
  To always send full quality, remove `this.#network = new Network(…)` in `ui/src/reader/reader.ts`.
- **Verified:** login, taps, swipes and logout in Chromium with a phone-sized screen (`ui/test/web.spec.ts`), and start on demand
  with `systemd-socket-activate` (`crates/comieye/tests/systemd.rs`). Pictures and rough times: [evidence/p13](plans/evidence/p13/README.md).
- **Unverified:** a real phone, Safari, HTTPS through a real proxy, and the systemd units in your own session.

## 10. Fit width with enlarging uses more than 1 GB

- **What:** at 3840x2160, a page enlarged to the full width has about 85 MB when decoded. A held key through 200 such pages reached
  1272 MB (one run without a window, highest value of all processes) and took 12.8 s. Before the limit was added, it was 1492 MB and 9.9 s.
- **Not affected:** the default mode, "fit both". Its numbers are under point 1.
- **To change:** `prepared_mb` under `[reading]`. The default is 256. With 128, only one page is decoded ahead: 1126 MB, but 23.3 s.

## 11. Choices the design left open

| Choice | Why | How to undo |
|---|---|---|
| Library folders are `[library] roots = ["/path"]` in `~/.config/comieye/settings.toml` | The design names no place for them | `crates/core/src/settings.rs` |
| An empty library folder counts as an unmounted disk, so nothing is marked as missing | The folder of an unmounted disk is usually there and empty | `scan()` in `crates/core/src/scan/mod.rs` |
| WebP is decoded with libwebp, written in C | The Rust decoder gave 44 pages/s, below the 45 of the held key. libwebp gives 78 | `webp()` in `crates/core/src/image/decode.rs` |
| Pages of a spread get the same height. Without enlarging, the smaller page sets it | Pages scanned at different sizes line up | `layout()` in `crates/core/src/image/layout.rs` |
| Images are never larger than 16384 pixels on a side, also in original size | Common graphics chips cannot draw more | `MAX_SIDE` in the same file |
| Shift leaves the first two pages alone, then pairs 3-4, 5-6 | The design says the cover is always alone | `units()` in `crates/core/src/units.rs` |
| The held key starts after 300 ms, and the 4.4 s limit is counted from then | Including the press, 200 pages took 4.25 s, which also passes | `HOLD_MS` in `ui/src/reader/reader.ts` |
| The screens are in English | The design does not say | texts in `ui/src` |
| At most 8 GiB are unpacked from one solid archive. Later pages show an error | Protects the disk from a damaged or hostile file | `MAX_UNPACKED_BYTES` in `crates/core/src/book/archive.rs` |
| `ComicInfo.xml` deep inside a solid archive (after 32 MiB) is not read | Otherwise a scan would unpack whole books | `MAX_FOR_INFO` in the same file |
| comieye uses its own copy of the crate `unrar` with one line changed | The newest release and the main branch of the original still have the fault | `vendor/unrar`, `[patch.crates-io]` in `Cargo.toml` |
| Later parts of a RAR set are not listed as books | The first part opens the whole book | `Subsequent` in `crates/core/src/book/rar.rs` |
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
| Order, folder and search are forgotten when the window closes | The design does not ask for more | `kept` in `ui/src/library/library.ts` |
| Books that cannot be read are listed with their error | You see which files are damaged | `LISTED` in `crates/core/src/search.rs` |
| Drives that cannot rename without replacing are refused, probably some network drives | Otherwise a file in the trash could be overwritten | `take` in `crates/core/src/trash.rs` |
| When a book is a link, only the link goes to the trash | What it leads to may be used elsewhere | `without_links` in the same file |
| `{dir}` of a book that is a folder means the folder around it | The same as for a file | `start` in `crates/comieye/src/commands.rs` |
| PDF pages that are one image give that image without PDFium, read by code of our own | PDFium does one thing at a time and would reach only about 30 pages/s | `image` in `crates/core/src/book/pdf.rs` |
| Text pages of a PDF count as 150 dots per inch in original size | PDF text has no pixels | `DOTS_PER_INCH` in the same file |
| History follows a book by its content, also when its old folder is not mounted at the moment | Moving a library to another folder or disk keeps the history. The cost: a copy added while the disk is away takes the history over | `absent` in `crates/core/src/scan/mod.rs` |
| When a book with history is renamed over another one, it keeps its own history, and the replaced book counts as missing | The content shows which book it is. A file without history that replaces a book counts as an edit | `find` and `store` in `crates/core/src/scan/moves.rs` |
| Books that failed because of the disk or a missing PDFium are read again at every scan | They would stay unreadable for ever | `try_again` in `crates/core/src/scan/analyze.rs` |
| No model of another company has reviewed the code | It would have sent the code outside this machine | Two reviewers of the same model read it instead |
| After a failed request the reader tries again after 0.5 s, then waits twice as long each time. A tap tries at once | A forgotten tab does not keep `comieye serve` running | `ui/src/reader/retry.ts` |
| Changing the window size keeps the place within a tall page. Changing the fit mode starts at its top | The design does not say | `#keepPlace` in `ui/src/reader/reader.ts` |
| One expected result in a browser test was changed: after `s` and `x` on page 5, the pair must contain page 5 | The old value had fixed the wrong behaviour. The design says that switching modes keeps the page on screen | "spreads pair pages" in `ui/test/reader.spec.ts` |
| Full screen belongs to the reader. Going back to the library returns to the window, and F11 does nothing in the library of the desktop window | The owner wants a window by default and full screen in the reader | `leaveFullScreen` in `ui/src/reader/reader.ts` |
| Thumbnails of the desktop (`~/.cache/thumbnails`) are not used | They exist only for books that a file manager has shown, are often smaller than ours, and would save only a little time, once | `draw` in `crates/core/src/thumbs.rs` |
| "Settings" in the library changes the settings file, one value at a time. Comments and all other values in the file stay | The owner asked for it. The file remains the only place for settings | `store` in `crates/core/src/settings.rs` |
| Only the desktop window can see and change the settings | They name folders of this computer and say what browsers may do | `only_desktop` in `crates/comieye/src/api/settings.rs` |
| The settings screen shows commands but cannot change them | The design says so: a command runs any program | `FILE_KEYS` in `crates/core/src/settings.rs` |
| A key does one thing in the reader. Giving it another action in "Settings" takes it away from the first | Otherwise one of the two would silently do nothing | `assign` in `ui/src/settings/keys.ts` |
| Only the keys of the reader can be changed, not those of the library (`/`, arrows, Enter) | The owner asked for it while trying the reader | `ACTIONS` in `ui/src/reader/keys.ts` |
| The button and the settings section are called "Image adjustments", not "Brightness". The switch for all of it is "Adjust images" | The owner found "Brightness" too narrow: contrast, saturation and sharpness are there too | `ui/src/reader/adjust-panel.ts`, `ui/src/settings/settings.ts` |
| Pages and thumbnails are sent as JPEG, not WebP | Measured afterwards on 16 generated pages of 1495x2160: JPEG takes 19 ms to encode and 9 ms to decode at 1200 KB, the fastest WebP setting 102 ms and 50 ms at 880 KB. For thumbnails WebP would save about 5 to 30% | `encode` in `crates/core/src/image/render.rs` |
| Thumbnails are in SQLite, not in files | The image and the stamp of its book are stored together, one query tells which covers in view exist, and there are no 100,000 small files. The speed was not compared | `crates/core/src/thumbs.rs` |
| Rotating (`r`) turns what is on screen, a spread as one, and is forgotten when the book is closed | The owner asked for a turn that is not stored. The server draws it, so the page fits the window and stays sharp | `turn` in `crates/core/src/image/render.rs`, `rotate` in `ui/src/reader/reader.ts` |
| "Open with…" in the menu of a book shows the program chooser of the desktop, only in the desktop window | It uses `xdg-desktop-portal`, which works on every desktop. The chosen program gets the real file and can change it | `crates/comieye/src/portal.rs` |
| The window opens in its last size, maximized or not. The position is left to the desktop, and closing in full screen does not bring full screen back | The owner wants the last size. Wayland does not let a program place its window | `storeSize` in `electron/main.js` |
| The speed checks still run in full screen, with the option `--fullscreen` | The results stay comparable with the recorded ones | `bench/run.js`, `electron/main.js` |
