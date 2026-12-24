# M3: acceptance

Measured on 2026-12-24 between 17:25 and 18:02, after the fixes from the final review, with no other work of this project running.
Other programs on the same computer kept the load average near 3. Medians, with the range in brackets.

| Acceptance item | Result | Limit | Evidence |
|---|---|---|---|
| Held key, 200 pages, desktop | 3952 ms (3941 to 3956), longest wait 34 ms (34 to 36) | 4400 ms, 70 ms | `electron.jsonl`, 5 runs, landscape |
| The same as spreads | 3930 ms (3923 to 3932), longest wait 52 ms (51 to 55) | 4400 ms, 100 ms | the same file |
| Memory while reading | 651 MB (601 to 694), spreads 741 MB (729 to 757) | 1000 MB | the same file. More in fit width with enlarging, see [review.md](../../../review.md) |
| Click in the library to the first page | 206 ms (185 to 233) | 300 ms | `click.jsonl`, 5 runs in Electron |
| Search in 100,000 books | slowest of 840 requests 53 ms | 100 ms | `node --no-warnings bench/search.js` |
| Scan of 100,000 unchanged books | 0.20 to 0.21 s, file information in memory | 10 s | `bench/scan.sh` |
| Window closed or killed | nothing left after 1 s, unpacked books deleted | 5 s | Electron without a screen, ended with SIGKILL and SIGTERM. `ui/test/reader.spec.ts` |
| Files added, edited, renamed, deleted | pass | | `crates/core/tests/scan.rs`, `ui/test/library.spec.ts` |
| `open_at` and brightness for one book | pass | | `ui/test/history.spec.ts`, `ui/test/brightness.spec.ts` |
| Spreads, cover, wide pages, shift | pass | | `crates/core/src/units.rs`, `ui/test/reader.spec.ts` |
| Move to trash and restore | pass with generated books | | `ui/test/actions.spec.ts`, `crates/core/tests/trash.rs` |
| Command on a difficult name, none from a browser | pass | | `ui/test/actions.spec.ts`, `crates/comieye/src/serve/tests.rs` |
| Four fit modes, with and without enlarging | pass | | `ui/test/reader.spec.ts` |
| RAR, 7z and PDF like a ZIP | pass with generated books | | `ui/test/archives.spec.ts`, `ui/test/pdf.spec.ts` |
| Phone browser | pass in Chromium with a phone-sized screen | | `ui/test/web.spec.ts` |
| Held key from another computer in the LAN | **open**, needs the owner | 7 s | |
| Two real books look alike | **open**, needs the owner | | generated books: `crates/core/tests/levels.rs` |
| Held key in portrait | 3942 ms (3939 to 3951), longest wait 35 ms (34 to 35), 607 MB (558 to 635) | 4400 ms, 70 ms, 1000 MB | `electron-portrait.jsonl`, 5 runs by the owner |
| The same as spreads | 3929 ms (3919 to 3934), longest wait 51 ms (50 to 53), 819 MB (794 to 870) | 4400 ms, 100 ms, 1000 MB | the same file |

## Other formats, held key without a window, 3 runs each (`headless.jsonl`)

| Book | Total | Longest wait |
|---|---|---|
| RAR, not solid | 3946 ms | 35 ms |
| 7z, not solid | 3947 ms | 34 ms |
| 7z, solid, while it is unpacked | 7864 ms | 100 ms |
| PDF with one image per page | 3943 ms | 34 ms |
| WebP, 100 pages | 1945 ms | 35 ms |
| PNG, 100 pages | 1951 ms | 34 ms |
| 2400x3467 pages, portrait, 1 run | 3948 ms | 36 ms |
| 2400x3467 pages, landscape in Electron, 1 run (`large-landscape.jsonl`) | 3940 ms | 34 ms |

`bench/run check` read the right number from all 200 pages, as single pages and as spreads.

## Compared with P6 (`compared.jsonl`)

Preparing 200 pages took 1838 ms and 19.9 s of processor time with P6, and 1874 ms and 20.4 s now. Both programs ran in turn, 5 times each.
That is 2% more, inside the limit of 5%. P6 itself took 1494 ms at noon, so the computer was slower now than then.

Time from the open request to the first page in the API: 141 ms for a known book and 141 ms at the first opening. The limit is 200 ms.
