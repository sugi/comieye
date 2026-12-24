# Open points

## To check on a real desktop

- [ ] Read real books. RAR books are read with a new library since 2026-12-24. `comieye scan --print-estimate` names each book that
      cannot be read
- [ ] Two real books with different paper and ink look alike. The values are in `[enhance]`, see [settings.md](settings.md)
- [ ] Move one book to the trash, restore it from the file manager, and press "Scan now". Its history should be back
- [ ] Start one of your own `[[commands]]` from the desktop window
- [ ] Read on a real phone, also in Safari: tap, swipe, and hold the phone in both directions. See [web.md](web.md)
- [ ] Another computer in the network: hold Space through a book of 200 pages in Chromium. Limit: 7 s
- [ ] A scan with a cold file cache. As root, run `sync; echo 3 > /proc/sys/vm/drop_caches`, then time `comieye scan`

## Not tried yet

- Archives made by WinRAR or 7-Zip themselves, and real PDF books, also with Japanese fonts that are not inside the file
- A real Japanese input method in the search field
- HTTPS through a real proxy, and the systemd units in a real session

## Before a release

- Choose the licence, add its text, and set `license` in `Cargo.toml` and `electron/package.json`
- Build packages with a real website and maintainer (`COMIEYE_HOMEPAGE`, `DEBFULLNAME`, `DEBEMAIL`), on an older Linux system
- Install the Debian package on a clean system. So far it was only unpacked and started

## To repair

- "Move to trash" on a RAR book in several volumes moves only the first volume
- The browser test "books found by a scan appear without moving the rows in view" failed once in full runs of `check.sh` on 2026-12-24.
  The list was one row off. Probable cause, not confirmed: when new books arrive in parts that do not fill a row, the place is
  rounded down each time (`set` in `ui/src/library/virtual.ts`)
- The browser test "a lost connection delays a held key, and no page is skipped" failed once in 3 full runs on 2026-12-24, and passed
  in 16 runs of its own. The cause is not known
- The 7 findings of low severity from the security scan of 2026-12-24
