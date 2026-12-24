# P9 brightness

## Books with different tones look alike

`cargo run --release -p comieye-core --example tones -- tones.png` makes the same 9 pages as four scans of different
brightness and corrects them. The figures are the most common dark and bright value of each finished JPEG, the same for all 9 pages.
In [tones.png](tones.png) the scans are side by side, in the order of the table. The upper row is before, the lower row after.

| Scan | Ink before | Ink after | Paper before | Paper after |
|---|---|---|---|---|
| usual scan | 25 | 0 | 236 | 255 |
| faded | 85 | 0 | 205 | 255 |
| dark paper | 0 | 0 | 160 | 255 |
| very faded | 130 | 0 | 240 | 255 |

The ink of the dark scan is drawn with the value 8. Shrinking the page sharpens edges and makes most of it 0.

`ui/test/brightness.spec.ts` checks the same on the canvas of the reader, and that the pages get their own tones back
when the correction is off.

## Panel

[Landscape](panel-landscape.png), [portrait](panel-portrait.png) and [phone](panel-phone.png). Two values belong to the book.

## Time to the first page of a book opened for the first time

**Provisional.** Other builds were running (load average 12 to 22 on 24 threads), so these figures decide nothing yet.
Repeat with `node bench/open.js --first` on a quiet machine. The limit is 200 ms.

Median of 20 openings for each run, in ms, for 3840x2160. "Without" has `auto_level = false`, so no page is sampled.

| Book | With levels | Without |
|---|---|---|
| JPEG, 1800x2600 (`standard.zip`) | 119, 123, 111, 143, 186, 147 | 106, 119 |
| JPEG, 2400x3467 (`large.zip`) | 140, 136 | 173, 137 |
| PNG | 133, 135 | 112, 135 |
| lossy WebP | 192, 207, 189 | 181, 179 |

- P6 measured 120 ms for the JPEG book.
- At first the first page waited for the samples before its own work started. WebP then took 232 to 268 ms, against 151 to 164 ms
  without levels. The samples are now read while the first page is decoded.
- WebP has no limit in the plan. It has little room below 200 ms, because decoding one page takes about 65 ms.

Measuring a page at screen size costs roughly 0.3 to 1 ms of about 47 ms of work per page. This is from the `pipeline` example, also under load.
The preparation time of all 200 pages was not measured.
