# Progress

Read this first when resuming. Rules: [autonomous-run.md](autonomous-run.md). Plan: [the plan](plans/2026-12-24-comieye.md).
Points for the owner: [review.md](review.md).

| Step | State |
|---|---|
| Plan check by an independent agent | done, fixes added to the plan |
| P1 workspace, checks, test books, benchmark | merged |
| P2 book reading and image steps | merged |
| P3 and P4 program, Electron shell, reader with spreads, fit modes and input | merged |
| M1 speed gate | inconclusive on 2026-12-24 at 13:30, because the screen was locked or asleep. Repeat with `bench/milestone m1` |
| P6 database, scan, settings | merged |
| P7 RAR and 7z | merged. Speed in `bench/run` not measured yet |
| P11 history and settings per book | merged. Speed in `bench/run` not measured yet |
| P9 brightness | merged. Speed in `bench/run` and `bench/open.js --first` not measured yet on a quiet machine |
| P10 library list, search and thumbnails | merged. Speed of the reader, scan and search not measured yet on a quiet machine |
| P8 PDF | in progress on `p8-pdf` in its own worktree |
| P5 delete the spike | waits for M1 |
| P12 trash and commands | merged |
| P13 web access | in progress on `p13-web` in its own worktree |

Next action: merge P8 and P13. Speed is measured when no agent works, for each merge commit against P6
(1494 ms and 16.0 s of processor time for 200 pages), and a slower merge is fixed or taken back. Then M1, P5, M2 and M3. Try M1 again from time to time.
