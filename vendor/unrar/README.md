# A copy of the crate `unrar` 0.5.8 with one fix

The original is <https://github.com/muja/unrar.rs>. It read 2048 characters where the name of the next volume is stored,
although the name is shorter and ends with a zero. That read memory outside the name, and could end comieye when it opened
a RAR book in several volumes. The fix is in `callback` in `src/open_archive.rs`: it reads up to the zero.

Tests, examples and the README of the original are left out. Remove this folder, and `[patch.crates-io]` and `exclude`
in the `Cargo.toml` of the repository, once a release of the original has the fix.
