# P1 speed baseline

Preparation time of the web worker reader from `m0b/`, headless Chromium, `standard.zip`, 5 runs each. Raw rows are in `prepare.jsonl`.

| View | Total | CPU time | Memory |
|---|---|---|---|
| 3840x2160 | 2738 ms (2718 to 2745) | 16.4 s (16.3 to 16.5) | 374 MB |
| 2160x3840 | 2852 ms (2842 to 2870) | 19.2 s (19.1 to 19.2) | 394 MB |

- Runs of the same code differ by about 1%, so the 5% limit in the plan stays.
- `bench/run check` read the page number from the canvas for 200 of 200 pages. With two pages swapped in the book it reported both.
- To repeat: replace `main.js` and `web-app-main.rs` in a copy of the spike (`spike/` in commit `97be634`), build `web-app`, and pass a script to
  `--server` that runs `web-app BOOK comieye spike echo`.
