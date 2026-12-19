# Release instructions

[日本語](release.ja.md)

zipdupes uses the MIT license. Distribute the entire directory, including the executable, LICENSE, licenses, SHA256SUMS, and the changelog and these instructions in both languages. Each dependency retains its own license.

## Build and test

Install stable Rust with rust-docs, a C compiler and Python 3.10 or later. Linux builds need glibc headers and static libraries. Use Visual Studio Build Tools for Windows MSVC builds. Windows GNU builds need MinGW-w64 and the static pthread library.

Follow `docs/testing.md` in the repository. Check dependencies with `cargo audit` and `cargo deny list`. The CI workflow in `.github/workflows/check.yml` targets Linux x86_64, Linux ARM64 and Windows x86_64 (MSVC). When you push a version tag in `v<version>` form, CI checks that the tag matches the Cargo.toml version and attaches archives of all three packages to a GitHub Release. These commands build and test the Linux x86_64 executable.

```sh
python3 tools/build.py x86_64-unknown-linux-gnu
python3 tools/safety.py target/x86_64-unknown-linux-gnu/release/zipdupes
python3 tools/verify.py target/x86_64-unknown-linux-gnu/release/zipdupes
```

The build script remaps paths to your home, Cargo home and working directory. It stops if the executable still contains any of the original paths. On Linux, use readelf to check that the executable has no INTERP or NEEDED entries. On Windows, inspect the DLL list with objdump. Stop distribution if the executable requires any DLL outside the standard Windows installation.

## Package the release

The Linux executable links the GNU C Library (glibc) statically. In a dedicated `glibc` directory, place the matching source archive, patches, copyright notices and GNU LGPL 2.1 text (COPYING.LIB). CI downloads the Ubuntu source package that matches the installed libc6-dev version.

```sh
python3 tools/package.py x86_64-unknown-linux-gnu target/x86_64-unknown-linux-gnu/release/zipdupes dist glibc
```

Choose a new output directory. For Windows MSVC, omit the final glibc argument. For Windows GNU, replace it with the directory containing the MinGW-w64 and winpthreads licenses. Unpack the release in a new location, run `sha256sum -c SHA256SUMS` there and check that the executable starts. Publish only builds that pass their runtime tests.

## Publish a GitHub Release

1. Update the version in Cargo.toml, run `cargo update --workspace` to update the version in Cargo.lock, and remove the unreleased markers from CHANGELOG.md and CHANGELOG.ja.md.
2. Commit the change, create a `v<version>` tag, and push the tag.
3. When all three CI targets succeed, CI publishes a GitHub Release with three archives named `zipdupes-<target>.zip`. It publishes nothing if the tag does not match the Cargo.toml version. It does not overwrite an already published release. To rebuild it, find the CI run that the original tag push started. GitHub allows a re-run only within 30 days of the original run. Confirm that you can still re-run it, delete the release, and then re-run it.
4. Download a published archive, unpack it in a new location, and run `sha256sum -c SHA256SUMS` and a startup check.

## Relink on Linux

Ship the glibc files and source.tar.gz with the Linux executable. The archive contains the zipdupes source code, Cargo.lock, dependency crates and the build script. You may modify glibc and reverse engineer the executable to debug those changes.

Configure your C compiler and linker to use the headers and static libraries from your modified glibc. Run the following commands on Linux on the target CPU. For ARM64, substitute `aarch64-unknown-linux-gnu` for the target name.

```sh
tar xzf source.tar.gz
cd zipdupes
CARGO_NET_OFFLINE=true python3 tools/build.py x86_64-unknown-linux-gnu
```

Find the executable at `target/<target>/release/zipdupes`.
