# M2: comparison after the merges

`compared.jsonl` compares builds in turn on 2026-12-24: P6 (`p6`), P11 (`p11`), P9 (`p9`), all merges (`main`), and `main` with each page
decoded once (`once`). Medians of 5 runs of `prepare`: 1729, 1710, 1776, 1749 and 1728 ms, so no merge is slower by more than 5%.

A held key (3 runs) needed 23.0 s of processor time with `main` and 15.1 s with `once`, at the same speed.

`headless.jsonl` is an unfinished batch from before the final review. [M3](../m3/README.md) replaces it.
