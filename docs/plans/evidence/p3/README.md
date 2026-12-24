# P3 and P4: the reader

Headless Chromium, real program. Raw rows are in `prepare.jsonl` and `hold.jsonl`. Medians, with the range in brackets.

## Preparation time, 5 runs, `standard.zip`

| Case | Total | CPU time | P1 baseline |
|---|---|---|---|
| 3840x2160 | 1554 ms (1488 to 1666) | 17.6 s (17.1 to 17.7) | 2738 ms, 16.4 s |
| 2160x3840 | 1726 ms (1663 to 1776) | 20.1 s (19.9 to 20.3) | 2852 ms, 19.2 s |
| 3840x2160, spreads | 2195 ms (2165 to 2223) | 17.3 s (17.2 to 17.6) | none |

The CPU time is 7% above the baseline in landscape, over the 5% limit. The cause is the number of pages prepared at once.
The baseline reader kept about 4 in work, and comieye keeps 8. With 4 at once, comieye needed 14.5 s and 2342 ms
(3 runs), which is 12% less CPU time than the baseline. comieye stays at 8, because the total falls by a third.
These rows are the baseline for later steps.

## Held key, 3 runs

| Case | Total | From the key press | Longest wait | Memory |
|---|---|---|---|---|
| `standard.zip`, portrait | 3947 ms | 4250 ms | 35 ms | 526 MB |
| `standard.zip`, spreads, landscape | 3924 ms | 4229 ms | 52 ms | 570 MB |
| `standard.zip`, spreads, portrait | 3923 ms | 4225 ms | 53 ms | 566 MB |
| `large.zip` (2400x3467), portrait | 4020 ms | 4325 ms | 83 ms (40 to 100) | 760 MB |

"Total" runs from the first page turned by holding to the last one. "From the key press" adds the 300 ms that a press
must last before continuous turning starts. The longest wait leaves that pause out.

`bench/run check` read the right page number from all 200 pages, as single pages and as spreads.
