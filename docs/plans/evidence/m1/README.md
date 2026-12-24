# M1: held key on the real screen

The owner ran `bench/milestone m1` on 2026-12-24 from 16:15 to 16:20. Electron, full screen, 3840x2160 landscape,
`standard.zip`, brightness correction and history on. Rows: `electron.jsonl`. Medians of 5 runs, with the range.

| Case | Total | Longest wait | Memory | Result |
|---|---|---|---|---|
| Limit, single pages | 4400 ms | 70 ms | 1000 MB | |
| Single pages | 3945 ms (3940 to 3953) | 34 ms (34 to 50) | 584 MB (568 to 596) | pass |
| Limit, spreads | 4400 ms | 100 ms | 1000 MB | |
| Spreads | 3923 ms (3916 to 3930) | 53 ms (52 to 53) | 913 MB (903 to 978) | pass |

- The first row was measured with an earlier build, while other checks ran. The other nine rows used the merge of P7 to P13.
- The memory of spreads is close to the limit.
- Portrait was not measured.
