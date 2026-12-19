# zipdupes

[日本語](README.md)

zipdupes searches folders and subfolders for ZIP files with duplicate contents, even when names or compression methods differ.

## Quick start

[Install zipdupes](docs/usage.en.md#installation), then replace `A` and `B` with your folders.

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

### Apply the saved deletion plan

`zipdupes apply` uses the plan currently stored in the [configured index database](docs/design.en.md#index-and-history). It does not read the CSV file. A new dry run for another folder discards the previous plan.

The following command rechecks the archives without deleting them. Check that the archives to delete and keep match the ones you reviewed in the dry run.

```sh
zipdupes apply --dry-run
```

**Back up your archives before you proceed.** Without `--csv`, the following command deletes all remaining targets in the plan without prompting or using the trash. Editing the CSV alone does not limit deletions.

```sh
zipdupes apply
```

[View a saved plan](docs/usage.en.md#view-a-saved-plan) · [Select deletions by CSV](docs/usage.en.md#select-deletions-by-csv) · [NAS example](docs/usage.en.md#preview-deletions-on-a-nas) · [Comparison scope](docs/cli.en.md#choose-which-archives-to-compare) · [Results and precautions](docs/usage.en.md#reading-the-results) · [Commands and options](docs/cli.en.md) · [Settings](docs/cli.en.md#settings)

[Design](docs/design.en.md) · [Development and testing](docs/testing.en.md) · [Releases](docs/release.md#release-instructions) · [Changelog](CHANGELOG.md#changelog) · [MIT license](LICENSE)
