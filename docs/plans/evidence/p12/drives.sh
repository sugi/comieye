#!/bin/bash
# Moves generated books to the trash with the real program, on drives that exist only inside a sandbox (bwrap).
# The home folder and the drives of this computer are not visible in there.
# Run it after `cargo build --workspace`: docs/plans/evidence/p12/drives.sh
if [ -z "$INSIDE" ]; then
  root=$(cd "$(dirname "$0")/../../../.." && pwd)
  exec bwrap --unshare-all --die-with-parent --clearenv --setenv INSIDE 1 --setenv PATH /usr/bin:/bin --setenv HOME /home/me \
    --tmpfs / --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64 --symlink usr/bin /bin --proc /proc --dev /dev \
    --tmpfs /home/me --tmpfs /drive --dir /drive/inner --tmpfs /drive/inner --ro-bind "$root/target/debug" /program \
    --ro-bind "$0" /drives.sh bash /drives.sh
fi

uid=$(id -u) data=$HOME/.local/share/comieye
mkdir -p ~/.config/comieye
make() { # DIR: a zip and a folder with three pages
  mkdir -p "$1/pages"
  /program/testbooks set /tmp/set >/dev/null 2>&1
  cp /tmp/set/png.zip "$1/book.zip"; cp "/tmp/set/folder book"/00[123].jpg "$1/pages"
}
# Inode, size and hash of each file. A copy would have another inode.
files() {
  find "$1" -type f ! -name '*.trashinfo' | while read -r f; do echo "$(stat -c '%i %s' "$f") $(md5sum <"$f")"; done | sort
}
# Fails when there are not exactly four files, so that nothing is never taken for equal.
same() { [ "$1" = "$2" ] && [ "$(wc -l <<<"$1")" = 4 ]; }

try() { # DIR: scan it, move both books to the trash, tell what happened
  rm -rf "$data"; printf '[library]\nroots = ["%s"]\n' "$1" >~/.config/comieye/settings.toml
  /program/comieye scan --no-thumbnails
  coproc APP { /program/comieye app; }
  local line; read -r line <&"${APP[0]}"
  local url token; url=$(grep -oP '"url":"\K[^"]+' <<<"$line"); token=$(grep -oP '"token":"\K[^"]+' <<<"$line")
  for id in 1 2; do curl -s -X POST -H "Cookie: comieye=$token" -w '  answer %{http_code}\n' "${url%%/}/api/books/$id/trash"; done
  kill "$APP_PID"; wait "$APP_PID" 2>/dev/null
}
succeeds() { # DIR TRASH
  local before; before=$(files "$1"); try "$1"
  [ -z "$(files "$1")" ] && same "$before" "$(files "$2")" && echo "  RESULT: all 4 files are in $2, with the same inodes and content" || echo "  RESULT: FAILED"
  find "$2" -name '*.trashinfo' -exec grep -H Path= {} \;
}
refuses() { # DIR
  local before; before=$(files "$1"); try "$1"
  same "$before" "$(files "$1")" && [ -z "$(find / -path '*Trash*/*/*' 2>/dev/null)" ] && echo "  RESULT: all 4 files are unchanged, and no trash has anything in it" || echo "  RESULT: FAILED"
}
clean() { rm -rf /drive/.T* /drive/inner/.T* /drive/books ~/.local; }

echo "1. On the drive of the home folder"; make ~/books; succeeds ~/books ~/.local/share/Trash
echo; echo "2. On another drive"; make /drive/books; succeeds /drive/books /drive/.Trash-$uid
echo; echo "3. The administrator has prepared .Trash there"
clean; mkdir -m 1777 /drive/.Trash; make /drive/books; succeeds /drive/books /drive/.Trash/$uid
echo; echo "4. The same without the sticky bit"
clean; mkdir -m 777 /drive/.Trash; make /drive/books; succeeds /drive/books /drive/.Trash-$uid
echo; echo "5. A drive inside a folder of another drive"
clean; make /drive/inner/books; succeeds /drive/inner/books /drive/inner/.Trash-$uid
echo; echo "6. The drive cannot have a trash"
clean; make /drive/books; chmod 555 /drive; refuses /drive/books; chmod 755 /drive
echo; echo "7. The drive has a trash, but the folder of the books is read-only"
clean; make /drive/books; mkdir /drive/.Trash-$uid; chmod 555 /drive/books; refuses /drive/books; chmod 755 /drive/books
echo; echo "8. A link is in the place of the trash"
clean; make /drive/books; ln -s /home/me /drive/.Trash-$uid; refuses /drive/books
