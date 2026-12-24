# P7 RAR and 7z books

Measured on 2026-12-24 in the container.
Other work was running on the machine (load 12 to 33 on 24 threads), so the times are rough and probably too long.
All books are generated. No real book was used.

## Trial of the two libraries

Both libraries are kept. The `standard.zip` pages (200 pages, 331 MB) were used, except where the table says 40 or 30 pages.

| Check | `unrar` 0.5.8 | `sevenz-rust2` 0.30.0 |
|---|---|---|
| List 200 pages | 0.62 ms | not measured alone; opening the book takes 0.6 ms |
| Read page 200 alone, not solid | 2.5 ms, reading 1625 KB for a 1619 KB page | 41 to 46 ms, reading about 1267 KB |
| Read the last page alone, solid | reads all 331 MB before it | 1588 ms with 30 pages |
| Unpack a solid book in order | stored: 99 ms for 200 pages. Compressed: 99 and 199 pages/s (40 pages, RAR4 and RAR5) | about 35 MB/s on one thread, 9.4 s for 200 pages |
| Encrypted files and encrypted names | recognised | recognised |
| Japanese paths and names | correct | correct |
| Book in several volumes | a later volume is recognised and refused, a missing next volume is an error. A complete set was not tried | not tried |

## The lock around UnRAR

UnRAR keeps one error state for the whole program, and it fills some tables at first use without a lock (`unpack30.cpp`).
So all calls go through one lock. This is what the lock costs with 8 threads:

| Book, not solid | With the lock | Without |
|---|---|---|
| Stored, 200 pages | 229 ms for all pages | 87 ms |
| Compressed RAR4, 40 pages of 1.65 MB | 84 to 85 pages/s | 613 to 660 pages/s |
| Compressed RAR5, the same pages | 71 to 86 pages/s | 563 to 721 pages/s |

A held key needs 50 pages/s. Reading alone stays above that.
With all steps of preparing a page (`pipeline`, 3840x2160, 8 threads), a compressed RAR5 is only just above it:

| Book | Pages/s | Read time per page |
|---|---|---|
| `standard.zip` | 130 | 0.4 ms |
| `plain.rar`, stored | 107 | 6.8 ms |
| Compressed RAR4 | 65 | 53 ms |
| Compressed RAR5 | 51 | 69 ms |
| `plain.7z`, LZMA2 | 64 | 54 ms |

The 7z reader has no such lock. Unpacking one page alone already takes 41 to 46 ms.

## Opening a book

Release build, middle value of 3 openings, file already in memory. "All sizes" is the last of the 3.

| Book | Open | First page decoded | Page 3 decoded | All sizes known |
|---|---|---|---|---|
| `standard.zip` | 0.4 ms | 24 ms | 45 ms | 38 ms |
| `plain.rar` | 1.3 ms | 40 ms | 67 ms | 369 ms |
| Compressed RAR4, 40 pages | 0.7 ms | 120 ms | 260 ms | 497 ms |
| Compressed RAR5, 40 pages | 0.5 ms | 82 ms | 174 ms | 333 ms |
| `plain.7z` | 0.6 ms | 84 ms | 157 ms | 169 ms |
| `solid.7z` | 0.3 ms | 82 ms | 229 ms | 9433 ms |

**A solid 7z does not keep up with a held key while it unpacks.**
Its pages arrive at about 21 per second (200 pages in 9.4 s), and a held key asks for 50.
After that the pages are ordinary files. The book is unpacked again at each opening.

## Limits

| Limit | Value | When it is passed |
|---|---|---|
| One page | `MAX_PAGE_BYTES`, as for ZIP | that page is an error, the others open |
| All files of one solid archive | 8 GiB, counted from the sizes in its headers | later pages are errors |
| Memory for a 7z decoder | 1 GiB | the page is an error |
| Data to unpack to reach `ComicInfo.xml` in a solid book | 32 MiB | the book opens without its information |

## Temporary folders

- Page files are named by number, so an entry name never chooses a path.
- The running program holds a lock on each folder. At the next start, only folders without a lock are deleted.
- `ui/test/archives.spec.ts` checks the folders after a normal end, after `kill -9` with a restart, and with a second program still running.

## Compressed solid RAR files in the repository

`testbooks/files/packed-solid-rar4.rar` and `packed-solid-rar5.rar` contain five generated pages.
They were made with `rars-cli` 0.13.6 (Apache-2.0), not with WinRAR:

    rars a --format rar29 --solid --level 5 packed-solid-rar4.rar ComicInfo.xml 第1話/*.jpg
    rars a --format rar50 --solid --level 5 packed-solid-rar5.rar ComicInfo.xml 第1話/*.jpg

The two pictures show a solid 7z and a compressed solid RAR with two pages side by side.

## Not tested

- Archives made by WinRAR or 7-Zip, and any real book.
- A complete book in several volumes.
- Speed on an idle machine, on the owner's PC, or with files that are not in memory yet.
