# P2 image steps

Run with `cargo run --release -p comieye-core --example pipeline BOOK...`. 8 threads, 1800x2600 pages, one page in 25 in colour.
The spike's `render_jpeg` gave 166 to 170 pages/s in landscape and 159 to 170 in portrait on the same book, run in turn with these.

| Book | 3840x2160 | 2160x3840 | Slowest step |
|---|---|---|---|
| JPEG | 182 to 191 pages/s | 187 to 195 | encode, 18 ms |
| PNG | 160 | not run after the last change | encode, 18 ms |
| lossy WebP | 78 | not run after the last change | decode, 68 ms |

- The `simd` feature of `jpeg-encoder` cut encoding from 19.9 to 17.9 ms per page, so it is on.
- WebP: the pure Rust decoder `image-webp` needed 116 ms per page and gave 44 pages/s, below the 45 of the held key.
  `webp` (libwebp in C) needs about 65 ms. comieye uses `webp`.
- Grey pages stored as RGB are reduced to one channel. That raised WebP from 68 to 78 pages/s.
- Proposed limit for WebP and PNG: the same 4.4 s for 200 pages as JPEG.
