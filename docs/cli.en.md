# Command reference

[日本語](cli.md)

## Settings

Edit [your settings file](usage.en.md#change-settings) to change the defaults for future runs. zipdupes only reads this file.

If the file has a syntax error or an invalid value for a known setting, edit the file directly. To avoid using the wrong database, zipdupes allows only help and version requests until you fix the error.

Command-line options override saved settings, which override the defaults below. To turn off a saved flag for one run, use the equals sign, as in `--stats=false`.

The settings file is `zipdupes.toml` in the user settings directory. On Windows, the path is `%LOCALAPPDATA%\zipdupes\zipdupes.toml`. On Linux, the path is `~/.config/zipdupes/zipdupes.toml`. If `XDG_CONFIG_HOME` is an absolute path, zipdupes uses `$XDG_CONFIG_HOME/zipdupes/zipdupes.toml` instead. Save the file as UTF-8 if you edit it directly.

On Windows, zipdupes looks for `zipdupes.toml` next to the default `index.sqlite3`. If absent, it reads the old `%APPDATA%\zipdupes\zipdupes.toml`. If neither exists, it reads only `lang` from `[display]` in `%APPDATA%\zipdupes\zipdupes.ini`. On Linux, if the TOML file is absent, it reads the same key from `zipdupes.ini` in the user settings directory.

The recommended template is [zipdupes.toml in the repository root](../zipdupes.toml). Copy the values you need into your settings file. zipdupes does not read a `zipdupes.toml` file from the current directory. Use single quotes for paths. For example, write `path = 'C:\Data\zipdupes\index.sqlite3'`.

| Setting | Meaning and values | Corresponding option |
|---|---|---|
| `display.lang` | Display language. Use `en` for English or `ja` for Japanese. The default is `en`. | `--lang en` or `--lang ja` |
| `display.sort` | Initial order in the interactive list. Values are `path`, `size` (largest first), and `kind`. The default is `path`. | `find --sort` |
| `display.stats` | Write statistics to standard error. The default is off. | `--stats` |
| `database.path` | Index database. Leave empty for the default database. Use an absolute local path otherwise. | `--db` or `--no-db` |
| `performance.threads` | Thread count. `auto` uses the smaller of the available CPU count and 8. Use a positive integer without quotes for a fixed count. | `--threads` |
| `search.extensionless` | Search for ZIP files without extensions. The default is off. | `--extensionless` |
| `search.include_hardlinks` | Show other paths to the same file. The default is off. | `--include-hardlinks` |
| `search.no_partial` | Hide partial matches. The default is off. | `--no-partial` |
| `search.union_coverage` | Check whether several archives together cover another archive. The default is off. | `--union-coverage` |
| `search.min_common` | Minimum number of common entries. The default is 1. | `--min-common` |
| `search.min_overlap` | Minimum for the larger coverage ratio. The range is 0 to 1. The default is 0. | `--min-overlap` |
| `search.min_jaccard` | Minimum for shared entries divided by the union size. The range is 0 to 1. The default is 0. | `--min-jaccard` |
| `verification.mode` | Verification during searches. Values are `metadata`, `on-delete`, and `full`. The default is `on-delete`. | `--verification` |
| `operation.keep` | Priority for the archive to keep. Values are `first`, `smallest`, `largest`, `oldest`, and `newest`. The default is `first`. | `--keep` |
| `operation.quarantine_dir` | Quarantine directory. Leave empty or use an absolute path to an existing folder. | `--quarantine-dir` |
| `operation.remove_empty_dirs` | Remove parent directories emptied by archive deletion. The default is off. | `--remove-empty-dirs` |

If you change `database.path`, the next run uses a different database. `show` and `apply` must read the same database as the dry run. While a plan remains, keep the setting unchanged or pass the same path with `--db`. `--db` and `--no-db` take precedence over `database.path`.

Settings do not enable automatic execution (`--auto`), the writable roots (`--modify-from`), the action (`--action`), or hard link replacement for equivalent archives (`--allow-equivalent-hardlinks`). Specify these options on each run. The `operation.quarantine_dir` setting also does not enable quarantine. Choose `--action quarantine` at startup or press `v` in the interactive list.

You can also select the display language with `--lang ja` for Japanese or `--lang en` for English. For example, `zipdupes --lang ja --help` shows command descriptions in Japanese. With no option or setting, zipdupes uses English regardless of the system language.

In Japanese, `verify` also displays its results in Japanese. Use `--lang en` in scripts that read status codes such as `MODIFIED`.

The display language does not affect CSV, JSON, or JSONL output. CSV headers and values such as `削除` (delete) stay in Japanese.

## Search and modification

`zipdupes [find] A [B ...]` scans the input directories recursively. To search a directory named after a command, use an explicit command such as `zipdupes find apply`. Global options can precede the command. Put the command first if you run `apply` or if a path has the same name as the command, as in `zipdupes apply --db state.db`. Options that correspond to a setting use the setting value when you omit them. Other flags stay off unless you specify them.

| Option | Description |
|---|---|
| `--cross-only` | Report only pairs that span different input roots. |
| `--include-hardlinks` | Show different paths to the same file as `HARDLINKED`. |
| `--ignore-multiplicity` | Count identical content once during searches. Safety checks for changes still count every occurrence. |
| `--union-coverage` | Check whether multiple distinct archives together cover all entries in another archive. |
| `--no-partial` | Hide partial matches. |
| `--min-common N` | Minimum number of common entries. Defaults to 1. |
| `--min-overlap R` | Minimum value for the larger of the two coverage ratios. Accepts 0 to 1. Defaults to 0. |
| `--min-jaccard R` | Minimum ratio of the number of common entries to the number of entries in the union. Accepts 0 to 1. Defaults to 0. |
| `--verification MODE` | Both `metadata` and the default `on-delete` use the ZIP central directory for searches. `full` also compares candidate contents. All modes recheck archives before making changes. |
| `--format FORMAT` | Defaults to `text`. Use `json` for an array, `jsonl` for one result per line, or `csv` (alias `list`) for CSV with a header. |
| `--sort ORDER` | Initial order in the interactive list. Values are `path`, `size` (largest first), and `kind`. The default comes from `display.sort`. |
| `--modify-from DIR` | Allow changes under this input root. Specify this option exactly once for `hardlink`. Other actions allow multiple roots. You can also use `--delete-from`. Paths that also belong to a root you did not specify remain protected. |
| `--keep POLICY` | The default, `first`, uses input order. `smallest` and `largest` use archive size. `oldest` and `newest` use modification time. Protected archives take priority. Input order breaks ties, followed by path order. |
| `--action ACTION` | `delete` removes the target. `hardlink` replaces it with a hard link to the archive you keep. `quarantine` moves it to quarantine. |
| `--quarantine-dir DIR` | Set the destination with this option or `operation.quarantine_dir`. Specify an existing directory on the same volume. A name conflict stops the operation. |
| `--allow-equivalent-hardlinks` | Allow hard link replacement when only the contents match. The archive you keep determines entry names, attributes, and other metadata. |
| `--interactive` | Select and confirm changes in the terminal. |
| `--remove-empty-dirs` | For delete only, remove empty parents up to but excluding the nearest input root. |
| `--auto` | Process all candidates that meet the protection and retention rules. |
| `--dry-run` | Check changes without modifying archives. Update the index and save the verified plan in the database. |

All three minimum thresholds apply only to `PARTIAL`. Changes require both `--action` and `--modify-from`. Choose at most one of `--interactive` and `--auto`. `--dry-run` takes precedence over execution.

### Choose which archives to compare

```sh
zipdupes find A B C --modify-from A --modify-from C --action delete --dry-run --format csv
```

Only archives in A and C qualify for deletion. The search compares archives within A, within C, and across A and C. It also compares A with B and C with B, but skips pairs within B. Add `--cross-only` to compare only pairs that span different inputs.

`--modify-from` also limits comparisons in a search without changes. By default, zipdupes compares all inputs. With this option, each pair must include at least one archive that zipdupes can modify. For union coverage, zipdupes checks whether other archives together cover an archive it can modify. It scans all inputs because protected archives can also supply the contents you keep.

### Replace duplicates with hard links within each directory

```sh
zipdupes find A B --modify-from A --action hardlink --dry-run --format csv
```

zipdupes searches A and B. It considers replacements separately in A and each of its subdirectories. Both archives must have the same parent directory. By default, their bytes must match exactly.

Specify `--modify-from` exactly once or the command stops before scanning. With multiple writable roots in interactive mode, pressing `h` exits with an error and `t` skips hard links. The same restrictions apply when you run `apply` on an older plan.

### Save a CSV report

```sh
zipdupes find A B --format csv > zipdupes-pairs.csv
zipdupes find A B --modify-from A --action delete --dry-run --format csv > zipdupes-deletions.csv
```

A regular search lists the match type, verdict, archive A, and archive B for each pair. For `UNION_SUBSET`, the archive B column contains a JSON array of all archives to keep. With `--dry-run`, the report lists only verified operations. Each row gives the action, match type, target, archives to keep, and target size in bytes. The target size can differ from the space you reclaim.

Without `--verification full`, a CSV deletion dry run limits decompression to potential exact matches, equivalent archives, and containment pairs. In this mode, `candidates` in `--stats` counts pairs before decompression. You will not see warnings about damaged file data in archives that zipdupes skips. Examples include partial matches only, two archives with no shared entries, and paths that match only through hard links to the same file.

Use `--verification full` to decompress the usual search candidates. Use `verify --deep` to check internal CRCs across unencrypted archives, including those outside the candidate list.

The CSV file uses UTF-8 without a byte order mark and CRLF line endings. `--format list` also produces CSV. Fields that contain commas or double quotes appear in double quotes. Each double quote inside a field appears twice. In paths, zipdupes displays backslashes, tabs, line feeds, and carriage returns as `\\`, `\t`, `\n`, and `\r`, respectively. It represents invalid UTF-8 bytes as `\xNN` in hexadecimal.

The header appears even when there are no results. The `results` count in `--stats` excludes the header. CSV output is incompatible with `--interactive` and with `--auto` when it makes changes. Warnings and plan details go to standard error.

### Interactive controls

Use the arrow keys, `PageUp`, and `PageDown` to navigate, including to collapsed group headings. Scroll horizontally with `[` and `]`. Press `Tab` to expand or collapse a group and `s` to sort. Press `/` to search, `n` for the next match, and `N` for the previous match. All safe candidates start selected. Press `Space` to toggle one selection or `a` to toggle all safe candidates.

Press `d` to delete, `h` to create hard links, or `v` to quarantine. Switching actions never adds candidates outside the original plan. Press `Enter` to review the changes, then `y` or `Enter` to confirm. Press `Esc` to go back or `q` in the list to cancel. For partial matches, review the list of unique files and type `DELETE` for each archive.

## View a saved plan

`zipdupes show [--db PATH] [--format text|csv]` reads only pending operations from the database you used for the dry run. It skips archive verification. If the dry run found no targets, `show` reports zero operations and `show --format csv` prints only the header. Both commands succeed. If the database holds no plan, `show` returns an error.

- `text` is the default. It shows the creation time in UTC and the action. It marks each input directory as modifiable or protected and lists the targets and archives to keep. The summary shows the pending count and estimated savings in logical and physical bytes. The creation time stays the same across batches. Older plans without a timestamp show an unknown creation time.
- `csv` writes only the [five dry-run columns](#save-a-csv-report). It omits the creation time and totals.

## Apply a saved plan

Use `zipdupes apply --remove-empty-dirs` to remove directories emptied by a deletion. The same option works with `find --action delete` in automatic and interactive mode. zipdupes stops at a nonempty directory or an input root. It skips unrelated empty directories, quarantine moves and hard link replacements.

A dry run leaves directories intact and does not store this option in the plan. `apply` uses the settings and options in effect when you run it, including with `--csv`. Use `--remove-empty-dirs=false` to keep directories for one run.

`zipdupes apply [--db PATH] [--csv PATH] [--dry-run] [--remove-empty-dirs]` rechecks the pending operations in the same database you used for `find --dry-run`. Use only a database you control. Without `--csv`, the command selects **all pending operations**. Without `--dry-run`, it makes the changes without prompting.

For an empty plan, `apply --dry-run` reports zero operations and succeeds. `apply` returns an error because there is nothing to execute and keeps the plan.

Each database holds one plan. When `find` opens the database with `--dry-run`, `--auto`, or `--interactive`, it discards the previous plan. You cannot use the old plan even if the new run fails or finds no targets. A regular search leaves it intact. A dry run that includes an operation requiring interactive confirmation (`PARTIAL` or `UNION_SUBSET`) saves no plan.

- `apply --dry-run` rechecks the selection and keeps the plan.
- `apply --csv PATH` accepts only a [five-column deletion CSV](usage.en.md#select-deletions-by-csv) from a dry run or `show --format csv`. Keep the header and at least one data row. You can remove or reorder rows. zipdupes deletes archives in CSV order. All five fields must match a pending deletion. A parse error, incorrect header, empty selection, duplicate target, or unmatched value stops the entire batch before deletion. The plan remains available while you correct the CSV.
- Unless you specify `--dry-run`, zipdupes clears the plan before rechecking the archives. On success, it saves only the operations you skipped. If verification or execution fails, no plan remains. Earlier changes can remain in place. Check the archives and run `find --dry-run` again.

## Indexing and verification

- `scan A [B ...]` saves the latest scan results.
- `baseline accept A [B ...]` records a whole-file hash for every valid archive it can currently read. It retains baselines for missing archives.
- `verify A [B ...]` rereads each archive in full. Add `--deep` to check entry CRCs as well. `UNCHANGED` means the whole-file hash matches, `MODIFIED` indicates a change, and `MISSING` means zipdupes found no file at the recorded path. `NEW` means the archive has no baseline. `CORRUPTED` indicates a parsing or integrity error. Unsupported formats also cause parsing errors. `UNVERIFIED` means verification could not complete. Without `--deep`, `UNCHANGED` does not guarantee the integrity of individual entries.
- `db stats` reports counts of distinct files, paths, entries, and other statistics in JSON. `db prune` removes paths it confirms are missing and file records with no remaining references. It returns the number of rows it removed.

With `find`, `scan`, `verify`, and `baseline accept`, use `--extensionless` (alias `--detect-extensionless`) to include ZIP files without extensions. `--hash-all` computes whole-file hashes for all archives. `--rehash` bypasses the cache. Both `verify` and `baseline accept` always recompute all whole-file hashes.

Use `--db PATH` to specify the local index. Only `find` accepts `--no-db`. It keeps the index in memory and saves no plan, history, or recovery data.

`--threads N` accepts a positive integer. The default is the number of available CPUs or 8, whichever is smaller. After the scan, `--stats` writes `STATS` followed by JSON statistics to standard error. Use `-h` or `--help` for help and `-V` or `--version` for the version.

## Data formats

Each JSON search result contains the fields below. Paths are for display only. zipdupes replaces characters it cannot convert. Do not use these paths as input to deletion scripts.

| Field | Type and meaning |
|---|---|
| `kind` | A string that identifies the [match type](usage.en.md#reading-the-results). |
| `left`, `right` | Path strings. For `SUBSET`, `right` contains all entries in `left`. |
| `others` | For `UNION_SUBSET`, an array of paths to the archives to keep, starting with `right`. Otherwise, an empty array. |
| `candidate` | A boolean. A value of `true` indicates a candidate match based on CRC and size. |
| `metrics` | `left`, `right`, `common`, `left_only`, and `right_only` are entry counts. `common_bytes`, `left_bytes`, and `right_bytes` count uncompressed bytes in common entries, entries unique to the left, and entries unique to the right, respectively. `left_ratio`, `right_ratio`, and `jaccard` range from 0 to 1. |

Search results, CSV reports, and `show` output go to standard output. Progress updates, warnings, plan details during dry runs and execution, and diagnostics go to standard error. The exit code is 0 on success, 1 for an execution error, 2 for an argument parsing error, and 130 when zipdupes detects an interrupt. A completed verification returns 0 even if it reports `MODIFIED`. Check the results and warnings in automated workflows.

## Reading the statistics

All values in the JSON output of `db stats` are integers. `files` counts distinct files and `entries` counts files inside archives. `paths` counts paths and `path_roots` counts associations between paths and input roots. `with_hash` counts distinct files with a whole-file hash. `with_strong` counts entries with a strong hash. `encrypted` counts distinct encrypted files and `invalid` counts distinct files that zipdupes could not parse. `user_version` is the schema version.

In the output of `--stats`, `paths` counts paths in the current scan. `cache_hits` counts distinct files for which zipdupes used the cache. `warnings` counts warnings during the initial scan and verification of decompressed contents. `candidates` counts candidate pairs before filtering, and `results` counts output records.

`hashes` counts hash calculations for archives and decompressed files. `expanded` counts entries that zipdupes decompressed. `hash_bytes` counts bytes read to compute whole-file hashes. `zip_bytes` counts bytes read to parse and decompress ZIP files. For `verify`, `scan`, and `baseline accept`, both `candidates` and `results` are 0 because these commands skip comparisons.
