# Others' crates that we changed

Not members of our workspace: our lints aren't run on them, and `rustfmt.toml`
here keeps our `cargo fmt` off them. The root `Cargo.toml` takes them in place
of the published ones (`[patch.crates-io]`), for every crate that depends on
them.

## gpui-base

- **From**: <https://crates.io/crates/gpui-base>, version 1.1.0 (the package's
  SHA-256 is `3de2f30a2c48143ede7656e7aab45684e39734f2f9eb087f4df2c71ac520c594`),
  made from commit `69b14e8f8481e4e675b179c38dfff33e29b304f5` of
  <https://github.com/longbridge/gpui-kit>, `crates/base`.
- **Licence**: Apache-2.0, `gpui-base/LICENSE-APACHE`. Copyright its authors.
- **Left out**: `benches`, `Cargo.lock`, `Cargo.toml.orig`,
  `.cargo_vcs_info.json`.

### What we changed

A part of a line can be drawn as something else, or not at all, while the text
stays what it is: `EditorState::set_conceals`. Live Preview of a note is made
with it (docs/rust.md). Its authors don't want this in the editor, so it is
ours to carry.

- `src/input/editor/conceal.rs` is ours whole, with its tests.
- Every other place says `Overterm`: in `src/input/` `mod.rs`, `base/kind.rs`,
  `base/element.rs` (a row is laid out without what is concealed),
  `editor/mod.rs` (it moves with the edits), `editor/lsp/inlay_hints.rs` (it is
  given to the soft wrap with the hints) and
  `editor/display_map/text_wrapper.rs` (a row breaks where what is seen does).

With nothing concealed the lists are empty, and every line goes the way it
went. Not looked after: the dots for spaces, which nothing here turns on, and
the caret in a line of right-to-left text with something concealed in it, which
is as it is with an inlay hint there.

### An upgrade

1. Our difference: `diff -ru` of the published folder of the version above
   (`~/.cargo/registry/src/*/gpui-base-<version>`) and `gpui-base` here. Save
   it.
2. Look whether the new version can do it by itself.
3. Put the new version's `src`, `tests`, `Cargo.toml`, `README.md` and licence
   here in place of the old, as they are, and commit that alone.
4. `patch -p1` with the difference, by hand where it doesn't take; every place
   is found by `Overterm`. Commit.
5. The new version, checksum and commit above, and `gpui-base` in the root
   `Cargo.toml`.
6. The tests of `overterm-editor` and `overterm-notes-view`, and its own: they
   need crates our `Cargo.lock` doesn't have (`criterion`, `gpui-fast`,
   `indoc`), so they are run in a copy outside the repository, with
   `--features test-support`. Without `gpui-fast` and the benches, take those
   lines out of the copy's manifest.
