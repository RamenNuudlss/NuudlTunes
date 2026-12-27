# Building NuudlTunes

Build with the Rust toolchain pinned in [`rust-toolchain.toml`](../rust-toolchain.toml).

## Local build

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask
```

Two tests expect Windows paths and fail on other systems: `restored_lookups_wait_for_a_retry_without_pausing_downloads` and `a_batch_lookup_skips_missing_files`.

Packages are written to `dist/<platform>/`:

- **Windows x64**: `.exe` (requires MSVC build tools)
- **Linux x64 / ARM64**: `.AppImage` (Ubuntu 22.04 / glibc 2.35; see [`release.yml`](../.github/workflows/release.yml) for dependencies and `appimagetool`)
- **macOS x64 / ARM64**: `.dmg` containing `NuudlTunes.app` (requires Xcode command line tools; ad-hoc signed, not notarized)

Optional flags: `--platform <name>`, `--out <folder>`, `--skip-build`.

## Publishing a version

1. Raise `version` in `Cargo.toml` and run `cargo check`, which writes it to `Cargo.lock` too.
2. Add a section with the same number to [`CHANGELOG.md`](../CHANGELOG.md). The app shows it in its update popup.
3. Push, then run **Actions > Release > Run workflow**.

The workflow builds the Windows and Linux files, publishes them as `v<version>` and checks that an older copy could install them. Apps that are open find the new version within six hours, others when they start.

The updater takes the file named `NuudlTunes-windows-x64.exe` or `NuudlTunes-linux-x64.AppImage` from the latest release and installs it only if its size and SHA-256 match what GitHub lists. Keep those names. Development builds never replace themselves.

## Interface

The interface is built with [CPUI](https://github.com/DEEIX-AI/cpui) (Apache-2.0) and drawn on the CPU, with the M PLUS 2 and Dela Gothic One typefaces and Lucide icons embedded. Colours, sizes and spacing are in `src/ui/theme.rs`, the styles in `src/preset.rs`.

Render a scene without a window to check a change:

```sh
cargo build
target/debug/nuudltunes --list-scenes
target/debug/nuudltunes --snap target/qa/library.png --scene library
target/debug/nuudltunes --snap target/qa/small.png --scene library --style shoyu --theme light --size 1024x600
```

Drive the app from a script of timed events and save what it shows (see `src/script.rs`):

```sh
target/debug/nuudltunes --list-keys --scene home
target/debug/nuudltunes --script script.json --marks target/qa/run
target/debug/nuudltunes --script script.json --snap target/qa/end.png --at mark:end
```

Script time runs `--speed` times faster than real time (4 by default). Set `FLACORA_HEADLESS_LIVE=1` and `NUUDLTUNES_HOME` to an empty folder to run real extensions.

## Names kept from Flacora

Extensions talk to the app through Flacora's protocol, so these keep their names: the `@flacora` event prefix, the `FLACORA_*` environment variables, `.flacora-` staging folders and `.fext` packages.

Windows resources embed the notices from `assets/licenses/`. Keep them when changing assets or packaging.
