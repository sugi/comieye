# How to run the implementation without stopping

The owner wants work to continue without waiting for answers, and reviews everything together at the end.
The design is in `superpowers/specs/2026-12-24-comieye-design.md`. The owner's `CLAUDE.md` comes first where rules differ:
no MCP servers, merge rather than rebase, `nice` for heavy background jobs.

## Keep going

- Follow `plans/2026-12-24-comieye.md`. Have it checked once by an independent agent, fix it and start.
- Commit each verified unit on a branch and merge it into `main` when its checks pass. The owner has approved this.
- For a choice the design leaves open, take the option that is easier to undo, and add it to the review list.
- If something is blocked, add it to the review list and continue with work that does not depend on it.
- If the held-key limit is still missed after two rounds of tuning, continue with everything outside the reader's
  display code. The choice of Electron then goes to the top of the review list. This replaces the stop in the design.

## Changes to the plan

These replace the waiting points in the plan.

| Plan | Unattended run |
|---|---|
| "Owner review" before a merge | Merge when all other boxes pass. Add the review to `docs/review.md` |
| M0b, third change on the portrait screen | Run it if the screen is in portrait. Otherwise put it on the review list and start P3 with that change, because it was the fastest version in headless runs |
| M1 and M2, portrait | Landscape decides whether work continues. Portrait is measured when the screen happens to be in portrait, and otherwise in M3 |
| M1 stop rule | Skip further reader display work, and continue as described above |
| P5, delete `spike/` | Look for files git does not track first. If a book of the owner is among them, move it to `local/`, which git ignores |
| P6, estimate on 100 real books | Provide the command and put it on the review list. Continue meanwhile |
| P12, desktop trash | Use a temporary home folder. The real trash goes on the review list |
| M3, rows for the owner | Collect them into one checklist |

Never turn the owner's screen or change its settings.

## Never do without the owner

- Push, publish, or send anything outside this machine.
- Change, move or delete real books. Trash is tested only on generated books in a temporary folder with its own trash.
- Import the owner's real library. Use generated books only.
- Weaken a limit or remove a test so that a check passes.

## Checking screens

- Most checks run in headless Chromium against the real program, with generated books. No window opens.
- For each screen, save screenshots in landscape, portrait and phone size, look at them, and fix what is wrong.
- Page order, spreads, fit modes and original size use generated pages with numbers and one-pixel patterns,
  so that a script can check them.
- Brightness: make copies of the same pages with faded and darkened tones. After correction, compare their paper white
  and ink black by number, and save the pages side by side for the owner.
- Speed is measured in Electron on the desktop, once per milestone and never in parallel with other work.
  This needs `XDG_RUNTIME_DIR=/run/user/1000` and opens full-screen windows for a few seconds.
  A locked or sleeping screen makes the result inconclusive, not a pass or a failure. Try again later.

## Leave for the owner

- `docs/review.md`: what to look at, in order of importance. Each entry has what was decided, why, how to undo it,
  and a command or screenshot to check it. Mark every claim as verified or unverified.
- `docs/progress.md`: the state of each step and the next action, updated at every merge, so that a new session can resume.
- One command that starts comieye with generated books, so that everything can be tried at once.
