# Progress

Read this first when resuming. Rules: [autonomous-run.md](autonomous-run.md). Plan: [the plan](plans/2026-12-24-comieye.md).
Points for the owner: [review.md](review.md).

| Step | State |
|---|---|
| Plan check by an independent agent | done, fixes added to the plan |
| P1 workspace, checks, test books, benchmark | merged |
| P2 book reading and image steps | merged |
| P3 and P4 program, Electron shell, reader with spreads, fit modes and input | merged |
| M1 speed gate | passed in both directions, run by the owner |
| P6 database, scan, settings | merged |
| P7 RAR and 7z | merged |
| P11 history and settings per book | merged |
| P9 brightness | merged |
| P10 library list, search and thumbnails | merged |
| P8 PDF | merged |
| P5 delete the spike | merged |
| P12 trash and commands | merged |
| P13 web access | merged. A real phone is open |
| M2 speed check of the merged work | passed. Done together with M3, because P13 was ready before the screen was |
| Final review by two agents | done, all findings fixed or on the review list |
| M3 acceptance | passed, except the rows that need the owner. See [evidence/m3](plans/evidence/m3/README.md) |
| Window by default, full screen only while reading | merged. Asked for by the owner after M3 |
| The window remembers its size | merged |
| Settings screen | merged |
| "Open with…" in the menu of a book | merged |
| Keys of the reader in the settings screen | merged |
| Rotate a page for as long as the book is open | merged |

Open work:

- The browser test "books found by a scan appear without moving the rows in view" failed once in full runs of `check.sh` on 2026-12-24.
  The list was one row off. Probable cause, not confirmed: when new books arrive in parts that do not fill a row, the place is
  rounded down each time (`set` in `ui/src/library/virtual.ts`).
- "Move to trash" on a RAR book in several volumes moves only the first volume.
- The findings of the security scan of 2026-12-24 at a152db2: 5 medium and 7 low. Of F1, only the read past the end of a name is fixed.
  The report is in the folder `CLAUDE-SECURITY-20261224-095322`, which is not in git.

Next action: the owner goes on with the checklist at the top of [review.md](review.md).
