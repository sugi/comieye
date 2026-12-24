# For the owner to review

Most important first. Each entry says what was decided, why, how to undo it and how to check it.

## 1. The speed on the real screen is not measured yet (M1)

- **What:** the window was not drawn on 2026-12-24 at 13:30, so the screen was probably locked or asleep. That is neither a pass nor a failure.
- **To do:** unlock the screen and run `bench/milestone m1`. It opens full-screen windows for about 80 seconds.
- **So far (headless Chromium, verified):** 200 single pages in 3.95 s with a longest wait of 34 to 35 ms, and as spreads
  in 3.92 s with 52 ms. See [evidence/p3](plans/evidence/p3/README.md).
- **Unverified:** the same on your screen, in landscape and portrait.
