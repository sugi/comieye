# What comieye offers, and how it works

[日本語](overview.ja.md)

comieye is a comic reader and library for one person, on the desktop of Linux, macOS and Windows and in web browsers.
It flips pages as fast as you can riffle a paper book, and reads PDF too, such as books you scanned yourself.
This page describes its strong points and the mechanism behind each of them.
To install and use it, see the [README](../README.md).

| What you get | How it works |
|---|---|
| [200 pages in about 4 seconds](#fast-page-turning) with a held key | 8 pages are prepared in parallel, and 4 wait ready to be shown |
| [The same reader on desktop and phone](#one-reader-for-desktop-and-browser) | One Rust program does the work, and one TypeScript UI shows it |
| [Quick search in 100,000 books](#a-library-of-100000-books) | A scan opens only new and changed files. Search reads one prepared text per book |
| [Scans that are easy to read](#automatic-brightness) | Paper white and ink black are measured and evened out for each book |
| [Many formats, few temporary files](#book-formats) | Pages are read directly from the archive wherever the format allows it |
| [Your books stay as they are](#safe-with-your-books) | The only change ever made is a move to the trash, by renaming |
| [Nothing left running](#nothing-left-running) | Every process ends with the window, when its work is done, or when idle |

## Overall structure

```mermaid
flowchart LR
  subgraph desktop[Desktop window]
    E[Electron] --> U1[UI]
  end
  subgraph phone[Phone or other browser]
    U2[The same UI]
  end
  U1 <-->|HTTP, this computer only| A[comieye app]
  U2 <-->|HTTP, with a password| S[comieye serve]
  A --> D[(SQLite)]
  S --> D
  A --> B[Book files]
  S --> B
```

Reading books, image processing, the library and the HTTP server are all in one Rust program, `comieye`.
Electron starts it and opens a window. The UI is written in TypeScript without a framework, and is built into the program.

## Fast page turning

Hold Space, and comieye turns 50 pages per second, or any other speed you set.
At that speed 200 pages take about 4 seconds. Measured, it was 3.95 seconds from the start of continuous turning, or 4.25 seconds
from the key press. The longest time between two pages was 34 ms, about two frames of a 60 Hz screen.

With 8 pages in progress at once, preparing one page takes about 49 ms:

| Step | Time per page |
|---|---|
| Read from the ZIP | 5 ms |
| Decode the image | 16 ms |
| Scale to the size on screen | 8 ms |
| Correct the brightness | 1 ms |
| Encode as JPEG | 20 ms |

One page after another, that would give only about 20 pages per second (calculated, not measured). These design choices make up the difference:

- **Parallel work.** Up to 8 pages are prepared at the same time. With 8 threads this gave 163 pages per second,
  about three times what a held key needs.
- **One request, many pages.** The UI asks once for "everything from here on", and the pages arrive one after another.
  There is no round trip for each page.
- **Decoded ahead.** The next 4 pages are turned into bitmaps in web workers before they are needed.
  Turning a page then only hands a finished bitmap to the canvas.
- **Scaled before sending.** Pages arrive at the size of the screen, so the UI has no large originals to scale down.
- **Grey stays grey.** Grey pages stored as colour are recognised and processed with one channel instead of three.
- **Unneeded work stops.** After a jump or a change of direction, a request whose pages are no longer needed is cancelled, and a new one starts at the new place.

The app sets the pace itself and ignores the key repeat of the system.
If a page is late, the current one stays on screen until it is ready.

## One reader for desktop and browser

The desktop window and a phone run the same UI against the same API.
`comieye serve` starts the server for browsers. Touch screens use taps and swipes.

- **Shared library.** The window and browsers use the same database. A book that you put down on the phone opens at that page
  on the desktop. History, book settings and thumbnails are shared too.
- **Adapts to the network.** On a slow connection the UI measures the transfer speed and asks for fewer pixels and
  lower quality. The page you stop at is loaded again in full quality.
- **Closed by default.** The server listens only on the computer itself. Any other address needs a password,
  which is stored only as an Argon2 hash. Some things stay with the desktop window, such as changing the global settings and starting other programs.

The traffic is plain HTTP. Outside your home network, use a VPN or an HTTPS proxy, as [web.md](web.md) explains.

## A library of 100,000 books

- **Scans open only what is new.** A scan compares size and modification time with the last one, and opens only new and changed books.
  While comieye runs, it also watches the folders and scans after changes.
- **Moved books keep their history.** A book that was moved or renamed is recognised by its size and a hash of its
  first and last 64 KB. If that does not point to one book, comieye does not guess.
- **Search finds any part of a name.** Path, title, series, author and tags are stored as one text,
  with upper and lower case and full and half width made equal. Search looks through that text directly.
  This also finds the one- and two-letter words common in Japanese, which the trigram index of SQLite misses.
- **An unmounted disk does no harm.** Books in a library folder that is empty or cannot be read are not marked as missing.

With 100,000 generated books, the slowest of 840 searches took 36 ms. A scan without changes took 0.2 seconds with the file
information already in memory. When it has to come from the disk, it can take much longer: an earlier estimate is about 14 seconds.

## Automatic brightness

Books scanned on different devices differ in how white the paper and how black the ink looks.
comieye evens this out while you read:

1. It samples 8 pages spread over the book, and leaves out colour, blank and very dark pages.
2. It finds the most common paper white and ink black, and takes the median for the book.
3. It maps these two values to pure white and black. Each page may differ a little from the book, by an amount you can set.

The sampling happens once, when a book is first opened, and the result is stored.
Every book can have its own brightness, contrast, gamma, saturation and sharpness.

## Book formats

| Format | How a page is read | Temporary files |
|---|---|---|
| ZIP, CBZ, folder of images | That page only | None |
| RAR, CBR, 7z | That page only | None |
| Solid RAR and 7z | Unpacked in order. Each page can be shown as soon as it is there | Until three other books were opened, or comieye ends |
| PDF | The embedded image if it fills the page, otherwise drawn by PDFium at screen size | None |

A solid archive packs all files into one stream, so a page can only be reached through all pages before it.
That is why comieye keeps the unpacked pages of these books on disk for a while. They are deleted when three other books
have been opened since, or when comieye ends.

Pages can be JPEG, PNG, WebP or BMP. The type is recognised by content, not by the file name.

## Safe with your books

- **Never rewritten.** Corrections, rotation and settings apply only to what is shown, and are stored outside the book.
- **Trash means one rename.** comieye never copies and then deletes. If a rename is not possible, the book stays where it is.
- **Damaged files stay contained.** A broken page shows an error in its place, and the others still open.
  Unpacked size and pixel count are limited.
- **PDF pages are drawn in a separate process** with limits on memory and time.
  Opening the file happens in comieye itself, without these limits.
- **History is protected.** Before an update changes the format of the library database, comieye saves a copy.

## Nothing left running

comieye installs no background service.

- The program of the desktop window ends with the window, even when Electron crashes, because it notices that the pipe between them has closed.
- Scans and thumbnails run in processes of their own, which return their memory when they end. Thumbnails are made at the lowest priority.
- `comieye serve` ends after 30 minutes without use. With systemd it can start when a browser connects.

## Limits

- comieye runs on Linux and on Windows. When you build it yourself, it also runs on Macs with Apple silicon. All speeds here were measured on Linux.
- Solid 7z books are slower while they unpack: a held key took 7.4 seconds for 200 pages.
- The look-ahead costs memory. Reading at 3840x2160 took about 570 MB in Chromium without a window, and about 650 MB
  in the desktop window. Fit width with enlarging can use more than 1 GB.
- There is no editing of tags and no download of book information.

[Decisions and limits](decisions.md) lists more.

## About the measurements

All numbers come from generated test books on one desktop computer with an Intel Core i9-12900T. Real books can differ.
Slower processors, network drives and reading over Wi-Fi were not measured, and can be slower.

| Number | How it was measured |
|---|---|
| 3.95 s, 4.25 s, 34 ms, 570 MB | `bench/run hold`: 200 JPEG pages in a ZIP at 3840x2160 in Chromium without a window, median of 5 runs, 2026-12-28 |
| 650 MB in the desktop window | `bench/run hold --electron`, median of 5 runs, 2026-12-24 |
| 7.4 s for a solid 7z | The same with `--book testbooks/out/bench/solid.7z`, 2 runs |
| 163 pages per second, time per step | `pipeline` in `crates/core/examples`, the same ZIP, one run, 2026-12-28 |
| 36 ms for a search | `node bench/search.js`, 2026-12-28 |
| 0.2 s for a scan | `bench/scan.sh`, 2026-12-24, before the latest changes to the scan |

## More

- [Design](design.md): requirements and the whole design
- [Decisions and limits](decisions.md): individual choices with their reasons
- [Settings](settings.md) and [Reading in a web browser](web.md)
