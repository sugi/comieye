# Open points

## To check on a real desktop

- [ ] Start one of your own `[[commands]]` from the desktop window
- [ ] Another computer in the network: hold Space through a book of 200 pages in Chromium. Limit: 7 s

## Not tried yet

- 7z archives made by 7-Zip itself, and real PDF books, also with Japanese fonts that are not inside the file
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
