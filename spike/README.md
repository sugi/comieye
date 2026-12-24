# Page-turn speed spike (throwaway)

Compares GPUI 0.3.0 with Tauri 2 (WebKitGTK) while 200 pages are shown one after another.
Both apps use the same Rust code to read, decode, resize and correct pages.

Run on the desktop you read on, not in a container without a GPU:

    ./run.sh                    # synthetic book, 3 repeats
    ./run.sh /path/to/book.zip  # your own JPEG/PNG ZIP

| Mode | Meaning |
|---|---|
| max | next page on the next screen refresh, if it is ready |
| hold50 | one page every 20 ms, like a held key at 50 pages/s |
| raw | Tauri: corrected pixels from Rust, drawn with WebGL2 |
| jpeg | Tauri: corrected page re-encoded as JPEG, shown as `<img>` |
| orig | Tauri: original file as `<img>`, no brightness correction |

`first_ms` is the time to the first page, `gap_max` the longest wait between pages, and `frame_p50`
the usual time between screen refreshes. `mem_mb` includes the WebKit processes.
A GPUI renderer marked `sw=true` or `llvmpipe` means no GPU was used, so the result does not count.
