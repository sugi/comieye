# P6 speed

Measured on 2026-12-24 in the container, with the file information already in memory.

| Check | Result | Limit |
|---|---|---|
| Scan of 100,000 unchanged books (`bench/scan.sh`), 5 runs | 0.15 to 0.16 s. A plain walk of the same files took 0.09 to 0.11 s | 10 s |
| First scan of the same 100,000 tiny books | 2.7 s, once | none |
| API time from open request to first page, known ZIP book (`bench/open.js`), 20 runs | 102 ms (82 to 147) | 200 ms |
| The same for a book opened for the first time | 120 ms (94 to 142) | 200 ms |
| Preparation time, 3840x2160, 5 runs (`prepare.jsonl`) | 1494 ms (1458 to 1586), CPU 16.0 s | P3: 1554 ms, 17.6 s |

Not measured: a scan with a cold file cache, because the container cannot clear it.
