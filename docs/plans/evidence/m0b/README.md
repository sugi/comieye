# M0b measurement notes

## Portrait screen, spike without changes

Run on 2026-12-24 at 10:45 on the owner's portrait screen, 5 runs, 200 synthetic pages at 50 pages/s.
The reported size was 2162x3841. The one-minute load average was 1.71 at the start.

| | Median | Range | Limit | Result |
|---|---|---|---|---|
| Total | 4.38 s | 4.37 to 4.42 s | 4.4 s | pass, with almost no spare time |
| Longest wait | 83 ms | 67 to 100 ms | 70 ms | **fail** |
| First page | 228 ms | 218 to 279 ms | none here | |
| Memory | 649 MB | 639 to 656 MB | 1.2 GB | pass |

The usual time between screen updates was 16.7 ms, so the portrait screen itself does not prevent 50 pages/s.

## The two changes, headless Chromium

These runs show direction only. Headless Chromium does not draw to the owner's screen.
Each figure is the median of 3 runs with no pacing, at 2160x3697.

| Version | Total | Memory |
|---|---|---|
| Spike | 7.12 s and 7.15 s in two batches | about 674 MB |
| `simd` feature | 7.16 s, 2 runs | 678 MB |
| One streamed connection, first version | 5.81 s | 1876 MB |
| One streamed connection, fewer copies | 5.82 s | 1138 MB, range 1090 to 1179 |

- The server never prepared more than 6 pages at once for the spike, although the page asks for 8. The stream reached 8.
  This confirms the limit on connections.
- `simd` cut the time to prepare one page by about 6%, for example from 47.0 to 44.3 ms. The total did not change.
- 6 pages at about 49 ms each is about 120 pages/s, far above the 28 pages/s shown. The server is therefore not the
  limit in these runs. What limits the browser side has not been profiled.
- One `simd` run gave no result within 30 s. The cause is not known.

## Portrait screen, the two changes

Run at 11:01 on 2026-12-24, 5 runs each in turn. The one-minute load average was 1.85 at the start.

| | Total | Longest wait | Memory | Result |
|---|---|---|---|---|
| One streamed connection | **4.43 s** (4.38 to 4.47) | 46 ms (40 to 47) | 721 MB | **fails** on the total by 0.03 s |
| `simd` feature | 4.40 s (4.38 to 4.47) | **84 ms** (83 to 100) | 629 MB | **fails** on the wait |

The stop rule applies: neither change passes.

## What limits the browser side

A trace of one headless run with the stream showed that Chromium decodes images from `img.decode()` one at a time.
The step `ImageController::ProcessNextImageDecodeOnWorkerThread` ran on one thread for 3.24 s of a 5.1 s trace, 111 images at
29 ms each. That allows about 34 pages/s, which matches the 35 pages/s shown in headless runs.
All portrait versions stayed near 45 pages/s, which fits the same limit with a faster decode. This was not traced on the portrait screen.
The trace file is 72 MB and is not kept.

## A third change: decode in web workers

Four web workers decode with `createImageBitmap`, and one canvas shows the result. It uses the streamed connection.
These are headless runs with a held key, medians of 3 runs.

| | Total | Longest wait | Memory |
|---|---|---|---|
| One streamed connection | 5.67 s | 51 ms | 975 MB |
| Web workers, 6 pages ahead | 3.98 s | 36 ms | 844 MB |

- With no pacing it reached 60 pages/s, which is the limit of the screen updates.
- An earlier version used about 1.7 GB. Passing plain buffers to the workers instead of `Blob` objects cut that.
- An earlier version showed 2 wrong pages out of 200. A worker can finish two images in a different order than it got
  them. Each reply now carries a page id. After that, 6 checks of 200 pages each found no wrong page.
- It has not been run on the portrait screen.

## Drawing the next pages at 1x1, and 4 pages ahead

The owner suggested drawing upcoming pages at 1x1 instead of using web workers, 4 pages ahead, with less memory.

Drawing at 1x1 does prepare the full-size image. After it, `img.decode()` took 0.1 to 0.7 ms in 5 of 6 tries and 38 ms in one.
Without it, `img.decode()` took 30 to 49 ms.

Headless runs with a held key, 2 runs each in turn (`headless-8.jsonl`):

| | Total | Longest wait | Memory, both runs |
|---|---|---|---|
| One connection, 4 ahead | 5.49 s | 50 ms | 781 and 1016 MB |
| 1x1, 4 ahead | 6.68 s | 66 ms | 736 and 914 MB |
| 1x1, 8 ahead | 6.81 s | 85 ms | 1006 and 1170 MB |
| Web workers (2), 4 ahead | 3.98 s | 39 ms | 871 and 1102 MB |

- Memory differs by up to about 235 MB between runs of the same version, so these runs do not rank the versions by memory.
- The 1x1 version used about 33 s of CPU against 24 s. Headless Chromium draws in software, so Electron may differ.
- `headless-7.jsonl` is one earlier run each. Its 1x1 rows used about 1.46 GB because the page did not release image data.

## Portrait screen, three versions with 4 pages ahead

Run at 11:52 on 2026-12-24, 5 runs each in turn (`portrait-3-three-versions.jsonl`). The one-minute load average was 0.86 at the start.
The figures are medians, with the range in brackets.

| | Total | Longest wait | First page | Memory |
|---|---|---|---|---|
| One connection only | 4.55 s (4.52 to 4.57) | 50 ms (50 to 50) | 194 ms | 778 MB (656 to 790) |
| Drawn first at 1x1 | 5.45 s (5.38 to 5.60) | 85 ms (77 to 96) | 214 ms | 712 MB (657 to 809) |
| **2 web workers** | **3.98 s** (3.98 to 3.98) | **34 ms** (33 to 40) | 171 ms | **651 MB** (639 to 786) |

- The web worker version meets the original limits of 4.4 s and 70 ms in every run. It also has the lowest median memory,
  but the memory ranges overlap.
- `portrait-3-memory.txt` splits memory by process. The page process varies most, from 209 to 369 MB in the worker version.
- The held-key pace itself sets the 3.98 s: 199 turns of 20 ms.
- In headless Chromium, 3 checks of the worker version found 200 of 200 pages correct each time (`headless-9.jsonl`).

## Files

`main.js` and `web-app-main.rs` are the latest changed spike files. `main-bitmap.js` is the first correct web worker version. `main-stream.js` is the version used for the
second portrait batch. The latest modes are
`stream-hold50-4`, `tiny-hold50-4` and `bitmap-hold50-4-2`. The numbers are pages ahead and web workers.
