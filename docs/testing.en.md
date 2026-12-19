# Testing

[日本語](testing.md)

## Nix development shell

On Linux (x86_64 or ARM64), [configure Nix](usage.en.md#install-with-nix) and run `nix develop` from the repository root. The shell provides Rust, Cargo, a C compiler, rustfmt, Clippy, rust-analyzer, and Python 3.

Run `nix flake check` to build the package, run the Rust tests, and verify the packaged executable's version. The Nix sandbox can block access to extended attributes, so the package build skips one test that checks whether files with the same owner qualify for hard linking.

To include that test, run `nix develop -c cargo test --locked` where you can read extended attributes.

## Run tests manually

Use stable Rust and Python 3.10 or later. The unit and integration tests generate inputs in temporary directories. Keep real data out of the tests.

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo build --release
cargo test --release scale_sparse -- --ignored
python3 tools/safety.py target/release/zipdupes
python3 tools/verify.py target/release/zipdupes
```

On Windows, replace `python3` with `python` and use `target/release/zipdupes.exe` in the last two commands. To test a release package, substitute the path to the packaged executable in both commands.

| Test | Coverage |
|---|---|
| archive | ZIP64, duplicate entry names, empty files, encryption, special formats, unsupported compression, CRC mismatches, and decompression limits |
| compare | Multisets, agreement with a simple all-pairs comparison, partial overlap thresholds, containment direction, and combined contents of distinct files |
| planner | Equivalence classes, containment chains and branches, retention priorities, protected archives, and empty or corrupt archives |
| db and os | Database initialization and reload, cache invalidation, path representation, file identity, permissions, and extended attributes |
| tui and cli | Shared selections, space estimates, separate verification baselines, and cancellation if an archive to keep disappears |
| csv_apply | Selective deletion in batches, preservation of the creation time, CSV export of pending rows, rejection of duplicate or mismatched rows, and refusal to reuse a completed plan |
| safety.py | Different payloads with the same CRC32 and size, deletion, retained contents, link counts, replacement, quarantine, refusal to delete an archive that changed after a dry run, and baseline verification |
| verify.py | Overlap thresholds, consistent dry-run CSV output across concurrency settings and runs with and without a database, same-size changes, renames, and rejection of quarantine name conflicts. On Linux, the tests also cover locks, permissions, links, and non-UTF-8 paths. |
| scale_sparse | Detection of 50,000 pairs with matching contents in synthetic metadata for 100,000 archives |

The tests use Python's `zipfile` and Rust's `ZipWriter` to generate ZIP files.

To test interactive mode, follow these steps.

1. Create folders A and B in a temporary directory. Place one copy of the same test ZIP file in each folder.
2. From their parent directory, run `zipdupes find A B --modify-from A --action delete --interactive`.
3. Check that zipdupes protects B and selects only the copy in A for deletion.
4. Press **Esc** to cancel. Check that the terminal restores input and the cursor.
5. Run the same command again. Press **Enter**, then **y**. Check that zipdupes deletes the copy in A and keeps the copy in B.

## Benchmark with 10,000 archives

```sh
python3 tools/bench.py target/release/zipdupes --count 10000
```
