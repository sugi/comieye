# For the owner to review

Most important first. Each entry says what was decided, why, how to undo it and how to check it.

## 1. The speed on the real screen is not measured yet (M1)

- **What:** the window was not drawn on 2026-12-24 at 13:30, so the screen was probably locked or asleep. That is neither a pass nor a failure.
- **To do:** unlock the screen and run `bench/milestone m1`. It opens full-screen windows for about 80 seconds.
- **So far (headless Chromium, verified):** 200 single pages in 3.95 s with a longest wait of 34 to 35 ms, and as spreads
  in 3.92 s with 52 ms. See [evidence/p3](plans/evidence/p3/README.md).
- **Unverified:** the same on your screen, in landscape and portrait.

## 2. Time for the first import

- **To do:** run `./run.sh scan --print-estimate /folder/with/100/books`. It measures 100 books and stores nothing.
- **Unverified:** the time on your real books. Nothing of yours was read. With 19 generated books, 100,000 books came to
  0.6 minutes for the list and 5.7 minutes for the thumbnails. Real books are larger, so expect more.
- **Also to do:** a scan with a cold file cache. As root, run `sync; echo 3 > /proc/sys/vm/drop_caches`, then time `./run.sh scan`.

## 3. Choices the design left open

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
