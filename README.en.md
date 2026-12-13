# zipdupes

[日本語](README.md)

zipdupes searches folders and subfolders for ZIP files with duplicate contents, even when names or compression methods differ. Both examples leave the archives untouched.

## Quick start

[Install zipdupes](docs/usage.en.md#installation), then replace `A` and `B` with your folders.

### Find duplicates

You can search one or more folders.

```sh
zipdupes A B
```

### Preview deletions in A only

Save the list of archives to delete and their matching copies to keep. The shell overwrites `zipdupes-deletions.csv` if it already exists.

```sh
zipdupes find A B --modify-from A --action delete --dry-run --format csv --stats > zipdupes-deletions.csv
```

zipdupes compares files within A and across A and B. It protects B and skips comparisons within B. The dry run saves the verified plan in the index database and prints warnings and statistics to the terminal.

[View a saved plan](docs/usage.en.md#view-a-saved-plan) · [Select deletions by CSV](docs/usage.en.md#select-deletions-by-csv) · [NAS example](docs/usage.en.md#preview-deletions-on-a-nas) · [Comparison scope](docs/cli.en.md#choose-which-archives-to-compare) · [Results and precautions](docs/usage.en.md#reading-the-results) · [Commands and options](docs/cli.en.md)

[Design](docs/design.en.md) · [Development and testing](docs/testing.en.md) · [Releases](docs/release.md#release-instructions) · [Changelog](CHANGELOG.md#changelog) · [MIT license](LICENSE)
