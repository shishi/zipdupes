# zipdupes

[日本語](README.ja.md)

zipdupes is a command-line tool that finds and cleans up duplicate ZIP and CBZ archives by comparing their contents. It finds archives with the same contents, and archives whose files are all in another archive, even when names or compression methods differ. It also searches subfolders.

## What sets it apart

Duplicate file finders usually compare whole files, so they miss ZIP files that hold the same contents but were compressed differently. zipdupes is built for archives.

- It looks inside, so it matches archives with the same contents even when the ZIP files themselves differ.
- It finds archives that you no longer need because another archive contains everything in them.
- It covers the whole cleanup: search, review a saved plan, recheck, and then delete, quarantine, or hard link.

## Features

- **Compares contents.** zipdupes ignores archive names, the file names inside archives, entry order, and compression methods.
- **Finds subsets.** Besides full duplicates, it [reports](docs/usage.md#reading-the-results) archives that another archive fully contains and archives that share only some files. By default, results other than identical archives are candidates based on CRC32 and size. Add `--verification full` to decompress the files and confirm the matches.
- **Verifies before it changes anything.** Right before each deletion or replacement, it rereads the target and the archive to keep and checks their hashes. It stops if an archive changed after the dry run.
- **Limits changes to the folders you choose.** With `--modify-from`, zipdupes changes only archives in the folders you name and keeps archives in the other input folders. This includes their subfolders, except for a subfolder that you also pass as a separate input without `--modify-from`.
- **Saves the dry run as a plan.** Review the plan, then apply all of it or delete only the archives you select in a CSV file.
- **Offers alternatives to deletion.** You can move archives to a quarantine folder or replace duplicates in the same folder with hard links. By default, [hard link replacement](docs/cli.md#replace-duplicates-with-hard-links-within-each-directory) applies only when the whole archives are identical. Add `--allow-equivalent-hardlinks` to include archives that match only in content. The [interactive view](docs/cli.md#interactive-controls) lets you choose archives one by one.
- **Reuses its index.** Later searches read the results for unchanged archives from the index database.
- **Checks archives for changes.** Compare archives with a saved baseline to [find modified, missing, and corrupted files](docs/usage.md#index-and-integrity-checks).

Search results are available as text, JSON, JSONL, and CSV. Messages are in English by default. Add `--lang ja` for Japanese. CSV headers are always in Japanese. See the [user guide](docs/usage.md#limitations-and-troubleshooting) for supported ZIP features and limits.

## Installation

zipdupes runs on Linux (x86_64 and ARM64) and Windows (x86_64).

On Linux with Nix, enable `nix-command` and `flakes`, then run this command from the repository root.

```sh
nix profile add .
```

To use a release binary or build from source, see the [installation instructions](docs/usage.md#installation).

## Usage

Replace `A` and `B` with your folders.

### Find duplicates

You can search one or more folders.

```sh
zipdupes A B
```

### Find and immediately delete duplicates and subsets

The two `find` commands below compare archives within A and between A and B. zipdupes deletes only archives in A. zipdupes skips comparisons within B. An archive in A qualifies for deletion if the archive you keep contains all its files, even if it also contains additional files.

**Back up your archives first.** `--auto` deletes verified targets without prompting or using the trash. To review the plan first, skip this command and start with the dry run.

```sh
zipdupes find A B --modify-from A --action delete --auto
```

### Preview deletions with a dry run

`--dry-run` leaves the archives untouched and saves the deletion plan in the index database. Use `zipdupes show` to check the result even when there are no targets. Review the archives to delete and keep in `zipdupes-deletions.csv`. The shell overwrites this file if it exists. Warnings and statistics appear in the terminal.

```sh
zipdupes find A B --modify-from A --action delete --dry-run --format csv --stats > zipdupes-deletions.csv
```

`zipdupes show` displays the saved plan like this.

```text
Created: 2026-01-15 09:30:00 UTC
Action: Delete
Input (Modifiable): /data/A
Input (Protected): /data/B
Planned operations: 2. Estimated savings: 15668 B logical / 20480 B physical (saved data, before rechecking)
Delete /data/A/photos.zip  Keep /data/B/photos-renamed.zip  EQUIVALENT  15292 B
Delete /data/A/vol1.zip  Keep /data/B/vol1-complete.zip  SUBSET  376 B
```

`EQUIVALENT` means that the contents match. `SUBSET` means that the archive to keep contains every file in the target.

### Apply the saved deletion plan

`zipdupes apply` uses the plan currently stored in the [configured index database](docs/design.md#index-and-history). It does not read the CSV file. A new dry run for another folder discards the previous plan.

The following command rechecks the archives without deleting them. Check that the archives to delete and keep match the ones you reviewed in the dry run.

```sh
zipdupes apply --dry-run
```

**Back up your archives before you proceed.** Without `--csv`, the following command deletes all remaining targets in the plan without prompting or using the trash. Editing the CSV alone does not limit deletions.

```sh
zipdupes apply
```

## Documentation

| Document | Contents |
|---|---|
| [User guide](docs/usage.md) | Installation, [results](docs/usage.md#reading-the-results) and [precautions](docs/usage.md#before-deleting-or-replacing-files), [saved plans](docs/usage.md#view-a-saved-plan), [selecting deletions by CSV](docs/usage.md#select-deletions-by-csv), and a [NAS example](docs/usage.md#preview-deletions-on-a-nas) |
| [Command reference](docs/cli.md) | All commands and options, [comparison scope](docs/cli.md#choose-which-archives-to-compare), [settings](docs/cli.md#settings), and output formats |
| [Design](docs/design.md) | How comparison and verification work, the index and history, and recovery after an interruption |
| [Development and testing](docs/testing.md) | Development environment, tests, and benchmarks |
| [Releases](docs/release.md) | Release builds and publishing |
| [Changelog](CHANGELOG.md) | Changes in each version |

## License

zipdupes is available under the [MIT license](LICENSE). The dependencies included in release packages have their own licenses.
