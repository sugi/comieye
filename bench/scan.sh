#!/bin/bash
# Time to scan 100,000 unchanged generated books: bench/scan.sh. Compared with a plain walk of the same files.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$(mktemp -d "${TMPDIR:-/tmp}/comieye-scan-XXXXXX")
trap 'rm -rf "$dir"' EXIT
python3 - "$dir/books" <<'P'
import io, os, sys, zipfile
root = sys.argv[1]
for i in range(100_000):
    folder = f"{root}/series {i // 50:04}"
    if i % 50 == 0:
        os.makedirs(folder)
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        z.writestr("1.jpg", str(i))
    with open(f"{folder}/book {i:06}.zip", "wb") as f:
        f.write(b.getvalue())
P
export COMIEYE_DATA=$dir/data
mkdir "$COMIEYE_DATA"
printf '[library]\nroots = ["%s"]\n' "$dir/books" > "$COMIEYE_DATA/settings.toml"
TIMEFORMAT='%R s'
echo -n "first scan: "; time target/release/comieye scan --no-thumbnails
for _ in 1 2 3 4 5; do
  echo -n "plain walk: "; time find "$dir/books" -type f -printf '%s %T@\n' > /dev/null
  echo -n "unchanged scan: "; time target/release/comieye scan --no-thumbnails
done
