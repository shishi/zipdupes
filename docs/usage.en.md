# Using zipdupes

[日本語](usage.md)

## Installation

### Install with Nix

On Linux (x86_64 or ARM64), enable `nix-command` and `flakes` in Nix. Run this command from the repository root.

```sh
nix profile add .
```

To try zipdupes without installing it, run `nix run . -- A B` with your folders in place of `A` and `B`. For development, see the [Nix development shell](testing.en.md#nix-development-shell).

### Release binaries and source builds

Download the archive for your OS and CPU from the GitHub Release and unpack it. Verify the SHA-256 checksums with SHA256SUMS before placing the executable in a directory on your PATH.

- On Linux x86_64 or ARM64, choose the statically linked glibc build for your CPU. Rename it to `zipdupes` and give it execute permission.
- On Windows x86_64, rename the Windows executable to `zipdupes.exe`.

To build from source, install stable Rust and a C compiler, then run `cargo build --release --locked`. For distribution, follow the [release instructions](release.md#release-instructions).

In Windows PowerShell, try this search.

```powershell
zipdupes.exe find A B --format json
```

## Change settings

Copy the recommended `zipdupes.toml` to the user settings directory if you do not already have one. Edit it as UTF-8. For Japanese, set `lang = "ja"` under `[display]`. Use `--lang en` for one run in English.

See [Settings](cli.en.md#settings) for file locations and options. The [recommended configuration](../zipdupes.toml) includes comments for each setting.

If you change `database.path` after a dry run, `show` and `apply` may use a different plan. Pass the original database path with `--db` to use the plan you reviewed.

## Reading the results

By default, zipdupes finds matches using each entry’s CRC32 and uncompressed size. It ignores file names, entry order and compression ratios, but counts repeated entries. Different files can share both a CRC32 value and a size. **Never delete an archive based on a candidate match alone.**

This example compares A against B only. It decompresses candidate entries to verify their contents.

```sh
zipdupes find A B --cross-only --verification full --format json
```

| Result | Meaning |
|---|---|
| `IDENTICAL` | Both archives have the same whole-file BLAKE3 hash. |
| `EQUIVALENT` | The entries match in content and, by default, in the number of occurrences. |
| `SUBSET` | The archive on the right contains every entry in the archive on the left. |
| `UNION_SUBSET` | Several archives together cover all entries in the target. |
| `PARTIAL` | The archives share some entries and each has unique entries. |
| `DISJOINT` | The archives share no entries. This result appears only for a two-archive comparison. |
| `HARDLINKED` | Different paths point to the same file. |

## Before deleting or replacing files

Deletion bypasses the trash. Back up your archives and stop other programs that might change them. In the [dry-run CSV](cli.en.md#save-a-csv-report), check both the target (`対象`) and the archive to keep (`残す書庫`). Shell redirection with `>` overwrites an existing output file.

Before each change, zipdupes rereads both archives and checks their identities, metadata and whole-file BLAKE3 hashes. For an exact match it skips a second decompression. For equivalent archives and subsets, it verifies CRC and BLAKE3 values as it decompresses entries. Within one run it reuses verified entry data for an archive to keep only after its whole-file hash matches again. For a subset match, only the archive whose contents the other archive covers qualifies for deletion. zipdupes never acts automatically on partial matches or matches that require several archives to cover one target.

Hard links share data and attributes. Editing either path affects both. If you allow links between equivalent archives, the target also takes on the other archive’s internal names, layout and compression method. The link count and change time of the archive you keep also change.

Before replacing any files, zipdupes checks the parent directories and attributes of all pairs. A dry run creates no links. Share restrictions or link count limits can still prevent creation during execution.

On Windows, zipdupes rejects volumes marked read-only and local volumes that do not report hard link support during the dry run. Some SMB shares allow hard links without reporting support. If the volume information is unavailable, zipdupes checks both archives’ data streams directly and stops if it cannot verify them.

Windows can still report a link count of one after creating a temporary link on an SMB share. If the file ID and attributes remain unchanged and match the temporary link, zipdupes reads the entire archive through the link to verify its hash. It stops before replacement if it cannot verify the file identity or contents. It reports the path of any unverified temporary link it leaves behind on standard error.

After an error, check the reported paths and any completed replacements before running another dry run. Completed replacements remain in place. No later operations run.

## View a saved plan

Use the same database as the dry run. If you specified `--db`, supply the same path again.

```sh
zipdupes show
```

[`show`](cli.en.md#view-a-saved-plan) lists pending operations and estimated space savings without rereading the archives. To check whether the archives have changed since the dry run, run `zipdupes apply --dry-run`.

## Select deletions by CSV

Run the [deletion preview](cli.en.md#save-a-csv-report) to create `zipdupes-deletions.csv`. Choose a database you control and use it for all steps. Copy the CSV to `zipdupes-batch.csv`. Keep the header and only the rows you want to delete now. Leave all field values unchanged.

Check the selected deletions without changing the archives.

```sh
zipdupes apply --csv zipdupes-batch.csv --dry-run
```

After you check the targets and the copies to keep, run the following command. It deletes the selected archives without prompting.

```sh
zipdupes apply --csv zipdupes-batch.csv
```

If any deletions remain, overwrite `zipdupes-batch.csv` with the pending rows. Keep the header and the rows you want to delete next.

```sh
zipdupes show --format csv > zipdupes-batch.csv
```

**Omitting `--csv` selects every remaining operation.** A CSV alone cannot restore a plan. To reuse an older CSV, repeat the preview and check that each selected row still matches the new plan.

## Index and integrity checks

On Linux, zipdupes stores the index at `$XDG_DATA_HOME/zipdupes/index.sqlite3` or, if that variable is unset, `~/.local/share/zipdupes/index.sqlite3`. On Windows it uses `%LOCALAPPDATA%\zipdupes\index.sqlite3`. When scanning a mounted NAS share, keep the database on a local disk of the machine running zipdupes.

The index records input paths and names inside archives. CSV files also contain paths. Keep these files outside directories you publish and review them before sharing.

```sh
zipdupes scan A B --hash-all
zipdupes baseline accept A B
zipdupes verify A B --deep
zipdupes db stats
zipdupes db prune
```

Check that your archives are healthy before you run `baseline accept`. A scan leaves the baseline unchanged. Use `verify` to detect differences and repeat `baseline accept` only when you intend to accept a new baseline.

## Preview deletions on a NAS

To run zipdupes directly on a NAS, change to the directory containing the executable. This Linux shell example limits deletion candidates to `incoming` and protects `library`. It keeps the index in the current directory. Reuse the same `--db` path on later runs.

```sh
./zipdupes find incoming library --modify-from incoming --action delete --dry-run --db ./zipdupes.sqlite3 --format csv --stats > "zipdupes-deletions-$(date +%Y%m%d-%H%M%S).csv"
```

To recheck all pending deletions, run this command in the same directory. Check the warnings and the CSV before you proceed.

```sh
./zipdupes apply --db ./zipdupes.sqlite3 --dry-run
```

To delete **all pending targets** without prompting, run the command below. To delete only [selected rows](#select-deletions-by-csv), add `--csv zipdupes-batch.csv` to both `apply` commands.

```sh
./zipdupes apply --db ./zipdupes.sqlite3
```

## Limitations and troubleshooting

- zipdupes supports ZIP64, Stored and Deflate. Check warnings for split archives, special entries and unsupported compression methods. Only whole-file matches count for encrypted archives. zipdupes leaves empty archives out of automatic changes.
- If a file is unreadable, check permissions and scan again. If the database is busy, wait for the other process to finish.
- On Linux SMB shares, zipdupes rechecks single-link archives when only the inode number changes. Rereading takes extra time. If a file changes during the scan, zipdupes warns you and excludes it from comparison. Check `paths` and `warnings` in `--stats`. Postpone deletion or replacement if the scan found fewer paths than expected.
- If replacement fails, check the file system, permissions, ownership and extended attributes. Quarantine requires an existing directory on the same volume.
- A common cover image in every archive can make the number of results grow quadratically. Check free disk space before saving the output.

[Commands and output](cli.en.md) · [Design and guarantees](design.en.md) · [README](../README.en.md)
