# P8 PDF books

Measured on 2026-12-24 in the container (24 threads), release build, with other work running at the same time (load
about 8). The speed on the desktop has not been measured.

## Trial of pdfium-render

`pdfium-render` 0.9.8 with the ready-made PDFium 8179 works, so MuPDF was not needed.

| Check | Result |
|---|---|
| Extra crates, build time | 15 crates, 8 s |
| Loading the library, opening a small book | 0.5 ms, about 0.1 ms |
| Drawing a text page at 1669x2160 | 7 to 9 ms |
| Drawing an 1800x2600 image page | 28 to 40 ms, one page at a time |
| Book with a password, broken file | clear errors |

PDFium can only do one thing at a time in a process, so a book of images could never go faster than about 30 pages/s.
Its API also does not tell whether an image has a mask or changed colours. comieye therefore reads image pages with a
small reader of its own, and uses PDFium for all other pages and for everything this reader does not understand.

## Speed

`cargo run --release --example pipeline`: 200 pages, 8 threads, from the file to the finished JPEG. Lowest and highest of
3 runs, except for the last row, which ran once.

| Book | 3840x2160 | 2160x3840 | Most memory |
|---|---|---|---|
| `standard.zip` | 128 to 159 pages/s | 132 to 157 pages/s | 166 MB |
| `image.pdf`, the same pages | 147 to 176 pages/s | 159 to 193 pages/s | 166 MB |
| `text.pdf` | 202 to 222 pages/s | 101 to 115 pages/s | 314 MB |
| The same images stored inverted, so that PDFium draws every page | 19 pages/s | 22 pages/s | 399 MB |

A book of 5,000 pages opens in 1.4 to 2.4 ms. The first page size is known after 6 to 7 ms and all sizes after 39 ms.

## Files from other programs

Books of three pages made with pdf-lib, PDFKit and jsPDF (grey JPEG, colour JPEG and PNG) and with Chromium. comieye
uses the embedded images of the first three directly. PDFium draws the images of Chromium, because they carry a colour
profile that comieye does not know. All pages were the right ones. PDFs of text from Chromium and two other PDFs found
on the machine open as well.

## Files made to do harm

- 12,000 randomly damaged files caused no crash (`DAMAGE_ROUNDS=6000` with the test `damaged_files_do_not_crash`).
- Files of a few KB whose forms draw each other made PDFium use more and more memory, 72 GB before the test was
  stopped. comieye now counts what the forms of a page add up to and refuses the page above 100 MB.
- This check could not see everything PDFium does, and it was skipped for encrypted and damaged files. Later on the same day
  it was replaced: PDFium now draws in a process of its own with a limit on memory and time. See
  [review.md](../../../review.md), point 8.

## Screenshots

`text-*.png` show a drawn text page in the three window sizes. `spread-phone.png` shows two pages drawn by PDFium: a
page with a stamp on top of the image and a page that is turned in the file.
