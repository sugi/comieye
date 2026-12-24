# P13 web access

Measured on 2026-12-24 in the container. Other work ran on the same machine at the same time (load average 8 to 14), so
the times are provisional. They come from Chromium without a window on the same computer, not from another device.

## Time for 200 pages

Release build, `testbooks/out/bench/standard.zip`, screen of 3840x2160. The network limit is the one of the Chrome developer tools.
"Lowest step" is the smallest image size and JPEG quality that the reader asked for while pages were turned.

```sh
cd ui
COMIEYE_BIN=../target/release/comieye node test/web-speed.ts BOOK [--mbit 50] [--hold] [--loopback]
```

| Network | Prepare all pages | Held key | Data | Lowest step |
|---|---|---|---|---|
| Loopback address | 1.59 to 1.92 s (5 runs) | - | 253 MB | full size, 90 |
| Own network address, no limit | 1.68 to 1.92 s (5 runs) | - | 253 MB | full size, 90 |
| 280 Mbit/s | 3.02 s (1 run) | 3.94 s (1 run) | 92 and 95 MB | 0.75, 70 |
| 50 Mbit/s | 4.38 s (1 run) | 4.70 s (1 run) | 26 MB | 0.35, 60 |

In full quality, 253 MB at 280 Mbit/s would need 7.2 s for the transfer alone. The times with a limit are reached because
the pages are smaller. The page at which the reader stops is loaded again in full quality.

## Screenshots

Phone size, 390x844, with generated books. The container has no Japanese fonts, so the titles are in Latin letters.

- `login-phone.png`: what a browser without a login gets.
- `library-phone.png`: the library after the login, with "Log out".
- `reader-right-to-left-phone.png` and `reader-left-to-right-phone.png`: the toolbar after a tap in the middle.

## Not measured

- A real phone, Safari on iOS, and another computer in the network. WebKit cannot start in this container because system libraries are missing.
- Times on an idle machine, and a comparison with the baseline.
- HTTPS through a real proxy. The tests only send the headers that a proxy adds.
- The systemd units in a real user session. `systemd-analyze verify` accepts them, and the program was started by `systemd-socket-activate`.
