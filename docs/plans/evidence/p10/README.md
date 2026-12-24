# P10 library list

Measured on 2026-12-24 in the container. Other work ran on the same machine at the same time, so the
numbers are provisional. Repeat them on an idle machine with `node --no-warnings bench/search.js` after a release build.

## Search speed

100,000 generated books. Each search runs in all 8 sort orders, 5 times. One time covers the whole request:
search, sort, total, 200 rows and the answer.

| Run | Load average | Slowest of 840 | Limit |
|---|---|---|---|
| `search.txt` | 9.0 | 59.1 ms | 100 ms |
| Two earlier runs of the same code | 15 to 24 | 74.1 ms and 66.9 ms | 100 ms |
| First version, which sorted in SQLite | 15 to 24 | 163.6 ms and 141.9 ms | 100 ms |

## Screenshots

The books are generated, and the colours are reduced to 256 to keep the files small.

- `library-landscape.png`: 1600x900, the screen the program starts with.
- `folder-search-portrait.png`: 900x1600, one folder with a search, and the first book chosen with an arrow key.
- `library-phone.png`: 390x844. The folders open over the books there.

## Not measured

- Search time on an idle machine and on the owner's computer.
- Time and disk space for the thumbnails of real books. Generated pages took about 41 KB each (3000 books, 123 MB).
