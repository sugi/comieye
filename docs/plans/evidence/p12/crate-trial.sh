#!/bin/bash
# Shows what the `trash` crate 5.4.2 does when a book cannot be renamed into a trash.
# Everything happens on drives that exist only inside a sandbox (bwrap). Needs the network once, to load the crate.
set -e
if [ -z "$INSIDE" ]; then
  work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
  mkdir "$work/src"
  printf '[package]\nname = "trial"\nedition = "2024"\n[dependencies]\ntrash = "=5.4.2"\n[workspace]\n' >"$work/Cargo.toml"
  echo 'fn main() { println!("  answer {:?}", trash::delete(std::env::args().nth(1).unwrap())); }' >"$work/src/main.rs"
  nice cargo build -q --manifest-path "$work/Cargo.toml" --target-dir "$work/target"
  bwrap --unshare-all --die-with-parent --clearenv --setenv INSIDE 1 --setenv PATH /usr/bin:/bin --setenv HOME /home/me \
    --tmpfs / --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64 --symlink usr/bin /bin --proc /proc --dev /dev \
    --tmpfs /home/me --tmpfs /drive --ro-bind "$work/target/debug/trial" /trial --ro-bind "$0" /trial.sh bash /trial.sh
  exit
fi

make() { rm -rf /drive/* /drive/.T* ~/.local; mkdir -p /drive/books/pages; for i in 1 2 3; do echo "$i" >/drive/books/pages/$i.jpg; done; }
show() { find /drive ~ -type f -printf '  %p\n' | sort; }

echo "1. The drive of the book has no trash, because its top folder is read-only"
make; chmod 555 /drive; /trial /drive/books/pages; show; chmod 755 /drive
echo "2. The drive has a trash, but the folder that holds the book is read-only"
make; mkdir -p "/drive/.Trash-$(id -u)"; chmod 555 /drive/books; /trial /drive/books/pages; show
