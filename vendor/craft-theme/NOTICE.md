# Notice

This directory is a copy of the `craft-theme` crate (`crates/theme`) from
https://github.com/storytold/craft-libs at revision
`0a6e42b80bfd586aee6ee1144aa98cf1ea37a844`, under the same license
(`MIT OR Apache-2.0`, see the `license` field in `Cargo.toml`; the two license
files are copied from that repository's root).

The only changes from the original:

- The display names of two built-in themes (the `name` field in their JSON
  files under `themes/`). Theme ids and all colors are unchanged.
  - the theme in `themes/artcraft.json` is named "Sky"
  - the theme in `themes/adwaita.json` is named "Slate"
- `Cargo.toml`: fields and dependencies that used `workspace = true` now carry
  the literal values from the craft-libs workspace at that revision, and the
  `[lints]` table is removed.

It is used through a `[patch]` entry in the root `Cargo.toml`.
