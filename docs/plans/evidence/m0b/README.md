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

## Files

`main.js` and `web-app-main.rs` are the latest changed spike files. `main-stream.js` is the version used for the
second portrait batch. The modes are `stream-hold50`, `bitmap-hold50-6` and `bitmap-check-6`.
