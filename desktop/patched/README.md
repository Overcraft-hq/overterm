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
