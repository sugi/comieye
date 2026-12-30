# comieye

<img src="electron/icon.svg" alt="" width="128" height="128" align="right">

[日本語](README.ja.md)

**A comic reader that flips pages as fast as you can riffle a paper book.**

Hold Space and fly through 200 pages in about 4 seconds.[^speed]
It reads ZIP, RAR, 7z and folders of images, and PDF too, such as books you scanned yourself.
On the desktop of Linux, macOS and Windows, and in web browsers. Made for one person: no accounts, no cloud.

- **Turns pages as long as you hold the key.** The next pages are prepared ahead. The default pace is 50 pages per second, and you can change it.
- **Made for large libraries.** New, changed and moved books are found by a scan. Search finds every word you type, anywhere in the name.
- **Even brightness.** Scans with yellow paper or pale ink are adjusted while you read. Each book can have its own values. The files do not change.
- **Remembers.** The last page of each book, reading time, and how often you finished it.
- **On the phone too.** `comieye serve` shows the same library in a browser, with taps and swipes.
- **Nothing runs in the background.** Closing the window ends the program.

comieye never changes a book. The only thing it can do to one is move it to the trash, when you ask for it.

For the technology behind these points, see [What comieye offers, and how it works](docs/overview.md).

[^speed]: Measured with a generated ZIP book of JPEG pages at 3840x2160 on one desktop computer with Intel UHD 770 graphics.
    Solid 7z archives and some PDF files, such as those that are mostly text, are slower, see [Decisions and limits](docs/decisions.md).

## Install

- [Linux](#linux) on x86-64 and arm64: an apt repository, `.deb`, `.AppImage` and `.tar.gz`
- [macOS](#macos) 13 and later on Apple silicon: a `.dmg`
- [Windows](#windows) 10 and later on x86-64: an installer

### Linux

On Debian 12, Ubuntu 24.04 and later, add the apt repository. `sudo apt update && sudo apt upgrade` then also updates comieye:

```sh
sudo apt update && sudo apt install ca-certificates curl &&
sudo curl -fsSL -o /usr/share/keyrings/comieye.asc \
  https://github.com/sugi/comieye/releases/latest/download/comieye.asc &&
echo 'deb [signed-by=/usr/share/keyrings/comieye.asc] https://github.com/sugi/comieye/releases/latest/download ./' |
  sudo tee /etc/apt/sources.list.d/comieye.list &&
sudo apt update && sudo apt install comieye
```

Or download a package from the [releases](https://github.com/sugi/comieye/releases):

| File | How to use it |
|---|---|
| `.deb` | The same package. Without the repository it gets no updates: `sudo apt install ./comieye_*.deb` |
| `.AppImage` | Other distributions: `chmod +x comieye-*.AppImage`, then start it |
| `.tar.gz` | Unpack it and start `comieye` inside. Ubuntu 24.04 and other systems that restrict user namespaces may refuse to start it. Use the `.deb` there |

On arm64, take the files with `arm64` in the name.

The commands below start with `comieye`. With an AppImage or `tar.gz`, type the path of that file instead.

### macOS

Download `comieye-*-arm64.dmg` from the [latest release](https://github.com/sugi/comieye/releases/latest), open it, and drag comieye
to "Applications". At the first start, macOS asks about a program from the internet: choose "Open".
There are no automatic updates: install a newer version over the old one.

In a terminal, write `/Applications/comieye.app/Contents/MacOS/comieye` instead of `comieye`.

### Windows

Download `comieye-*-setup.exe` from the [latest release](https://github.com/sugi/comieye/releases/latest) and start it. It installs comieye for
your account only. There are no automatic updates: install a newer version over the old one.

The installer is not signed, so Windows can say that it does not know the program. "More info" and then "Run anyway" starts it.
`SHA256SUMS` in the same release has the checksum of the file, which `Get-FileHash` in PowerShell shows.

In PowerShell, commands such as `serve` and `scan` and the opening of a book belong to two different programs:

```powershell
& "$env:LOCALAPPDATA\Programs\comieye\resources\comieye\comieye.exe" serve
& "$env:LOCALAPPDATA\Programs\comieye\comieye.exe" BOOK
```

Remove comieye in the settings of Windows, under the installed apps. Your settings and history stay in `%APPDATA%\comieye` and
`%LOCALAPPDATA%\comieye`. Delete these folders if you do not want them any more.

## Use

1. Start `comieye`, press "Settings" and add the folders of your books.
2. Click a book to read it. `comieye BOOK` opens one book directly.

The first import takes a while. `comieye scan --print-estimate FOLDER` tells how long, and stores nothing.

The screens are in English, French, German, Japanese, Korean, Simplified Chinese, Spanish or Traditional Chinese, after the language of the system or browser. "Settings" in the desktop window can choose another one.

- For a phone or tablet, see [Reading in a web browser](docs/web.md)
- All settings: [Settings](docs/settings.md)
- What comieye cannot do: [Decisions and limits](docs/decisions.md)

### Keys in the reader

These are the defaults. "Settings" in the library changes them.

| Key | Action |
|---|---|
| Space, Shift+Space | next or previous part of the page, then turn. Hold to turn quickly |
| ← → | turn in the reading direction |
| Page Up, Page Down, Home, End | previous, next, first, last page |
| ↑ ↓, mouse wheel | scroll |
| `b`, `w`, `h`, `n` | whole page (best fit), fit width, fit height, original size |
| `u` | allow enlarging |
| `s`, `x` | spread on or off, shift the pairing by one page |
| `d` | reading direction |
| `r` | rotate the page to the right, until the book is closed |
| `a`, `o` | image adjustments, other settings of this book |
| F11, `f` | full screen on or off while reading, also with the button in the toolbar. On a Mac use `f`, because F11 normally shows the desktop |
| Esc | end full screen, then back to the library |

## Build

You need Rust 1.100, Node.js 22.18 or later, and a C compiler. The first build downloads the PDFium library and Electron.

```sh
./build.sh          # builds everything
./run.sh            # starts the window. ./run.sh BOOK opens one book
./run.sh serve      # any other command of comieye works the same way
./trial.sh          # a window with generated books. Your own books and settings are not touched
./check.sh          # all checks except speed. ./check.sh lint runs one part
```

On a Mac with Apple silicon, these commands work too. `./package.sh` makes a `.dmg` that is not
signed by a developer whom Apple knows, so macOS blocks it at first on any Mac that downloads it. For releases, GitHub Actions signs
the app with `contrib/package/sign-macos.sh`.

On Windows on x86-64, run them in Git Bash, with the C++ build tools of Visual Studio installed. `./package.sh` makes the installer.

`./package.sh` makes the packages in `target/packages`. On Linux they need at least the glibc version of the computer that built them.
`contrib/package/build.sh` makes them in a Debian 12 container instead, and needs podman.

To publish a release, set the version in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, commit both, and push a tag
with the same version, such as `v0.1.0`. GitHub Actions then runs the checks, builds the packages and publishes them.
A version with a hyphen, such as `v0.3.0-rc1`, becomes a test release.

[Design](docs/design.md) and [Decisions and limits](docs/decisions.md) explain how comieye works and why.
Please report security problems as described in [SECURITY.md](SECURITY.md).

## Licence

Either of these, as you prefer: [Apache License 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT).
Packages also contain other software. Its licences are in `resources/licences` inside the package,
or in `Contents/Resources` on macOS.

Unless you say otherwise, any contribution you submit for inclusion in comieye, as defined in the Apache License 2.0,
is licensed under both, without further conditions.
