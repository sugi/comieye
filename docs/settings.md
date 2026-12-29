# Settings

"Settings" in the library of the desktop window changes most values. They are stored in
`~/.config/comieye/settings.toml`, on Windows in `%APPDATA%\comieye\settings.toml`. You can also edit that file yourself. Comments in the file stay.
A value that is not in the file has its default.

The language is not in the file, because it only applies to the desktop window. Browsers show the screens
in their own language.

These are the default values, with one example of a command:

```toml
[enhance]
enabled = true
auto_level = true
target_white = 255
target_black = 0
page_adapt = 0.3      # 0 = same for the whole book, 1 = each page on its own
color_pages = false   # also level colour pages
gamma = 1.0
brightness = 1.0
contrast = 1.0
saturation = 1.0
sharpness = 1.0

[view]
fit = "both"          # width, height, both, original
allow_upscale = false
spread = false
direction = "rtl"

[reading]
open_at = "resume"    # or "start"
pages_per_second = 50
prepared_mb = 256     # memory in MiB for pages that the reader keeps ready

[library]
roots = []            # folders with books, such as ["/home/me/comics"]
allow_delete_from_web = false

[[commands]]
name = "Open folder"
run = ["xdg-open", "{dir}"]
```

- A book can have its own values for `[enhance]`, `[view]` and `open_at`. Set them in the reader.
- Commands can be changed only in the file, because a command runs any program. `{path}` is the book, `{dir}` its folder
  and `{title}` its title.
- `[web]` is described in [web.md](web.md#settings).
- `[keys]` holds the keys of the reader. "Settings" is the easier way to change them.
