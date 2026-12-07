# Contributing

Thanks for helping out! A few notes to make it easy:

## Running from a checkout

You need [Rust](https://rustup.rs) 1.85 or newer.

```bash
cargo run                               # open the app
cargo run -- --doctor                   # what it detects on your computer
cargo test -- --nocapture               # unit tests and the smoke test
make check                              # what CI runs: rustfmt, clippy, tests, desktop-file-validate
```

The smoke test (`tests/smoke.rs`) uses stand-in `claude`, `claude-desktop`, `code`, `xdg-mime` and terminal commands in a temporary home folder, so it doesn't need any accounts. It only ever stops processes it started itself, so a Claude Desktop you have open is left alone.

To see the window without touching your own profiles, point `HOME` at a temporary folder. `PFC_SCREENSHOT=out.png` saves a picture of the window and quits (add `PFC_SCREENSHOT_DIALOG=new` or `settings` to open a dialog first, and `PFC_SCREENSHOT_SIZE=700x600` to pick the size).

## Guidelines

- **Keep dependencies few.** The app is one program that runs on any distro; new crates need a good reason.
- **The program must run on old and new distros alike.** Release builds are made on Ubuntu 22.04 (the oldest glibc CI covers), and CI runs them on Arch, Fedora, openSUSE, Debian and Ubuntu.
- **Never modify the user's default Claude folders** (`~/.claude`, `~/.config/Claude`), and never delete anything the app didn't create. Generated files carry a `# pfc-linux:managed` marker, which is how the app knows what it owns.
- **Never log sign-in codes or tokens.**
- **Keep the wording plain:** the app is for people who just want their accounts to work.
- **New distro, terminal or editor support:** add a check to `tests/smoke.rs` where possible. If a distro needs a different package name, update `install.sh`, the README and the CI matrix in `.github/workflows/ci.yml`.

## Releasing

1. Bump `version` in `Cargo.toml` (then run `cargo check` so `Cargo.lock` follows), `Version:` in `packaging/rpm/pfc-linux.spec` and `pkgver` in `packaging/arch/pfc-linux/PKGBUILD`, and add a `CHANGELOG.md` entry.
2. Tag and push: `git tag v2.0.1 && git push --tags`. The Release workflow builds the program tarball, `.deb`, `.rpm` and source tarball and attaches them to a GitHub release.
3. Update the AUR package: copy the PKGBUILD into your AUR clone, run `updpkgsums` and `makepkg --printsrcinfo > .SRCINFO`, then commit and push.

## License

PFC - Linux is licensed under the GNU General Public License v3.0 or later. By sending a contribution, you agree that it is licensed under the same terms.
