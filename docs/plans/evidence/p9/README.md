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

