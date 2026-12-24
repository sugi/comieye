# comieye

A comic reader and library for one person. It reads ZIP, RAR, 7z, PDF and folders of images, on the Linux desktop and in web browsers.

## Try it

```sh
./trial.sh          # a window with generated books
./trial.sh serve    # the same books in a web browser on this computer
```

Your own books, settings and trash are not touched. Everything stays in `testbooks/out/trial`.

## Use it

1. See how long the first import takes: `./run.sh scan --print-estimate /path/to/your/books`. This stores nothing.
2. Start the window with `./run.sh`, press "Settings" and add the folders of your books.
3. From then on, start the window with `./run.sh`, or open one book with `./run.sh BOOK`. The window opens in the size it had when it was closed.

For a phone or tablet, see [docs/web.md](docs/web.md). All settings are in [docs/settings.md](docs/settings.md).

## Make packages

`./package.sh` builds a Debian package, an AppImage and a `tar.gz` for Linux on x86-64 in `target/packages`.
`./package.sh rpm` builds an RPM and needs `rpmbuild`. The top of the file lists more formats.

- An installed comieye opens the window with `comieye [BOOK]`. `comieye serve`, `password`, `scan` and `page` work in a terminal.
- A package needs at least the glibc version of the computer that built it. To support older systems, build on the oldest one.
- The texts of all licences are in `resources/licences` inside the package.

## Keys in the reader

These are the defaults. "Settings" in the library changes them.

| Key | Action |
|---|---|
| Space, Shift+Space | next or previous part of the page, then turn. Hold to turn quickly |
| ← → | turn in the reading direction |
| Page Up, Page Down, Home, End | previous, next, first, last page |
| ↑ ↓, mouse wheel | scroll |
| `f` | next fit mode |
| `u` | allow enlarging |
| `s`, `x` | spread on or off, shift the pairing by one page |
| `d` | reading direction |
| `r` | rotate the page to the right, until the book is closed |
| `a`, `o` | image adjustments, other settings of this book |
| F11 | full screen on or off while reading, also with the button in the toolbar |
| Esc | end full screen, then back to the library |

## Work on it

- `./check.sh` runs all checks except speed. `bench/run --help` explains the speed checks.
- [Design](docs/design.md), [decisions and limits](docs/decisions.md), [open points](docs/open-points.md)
