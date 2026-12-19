# Design and guarantees

[日本語](design.md)

## Scanning and comparison

`main` selects the command and the order of operations. `scan` normalizes the input roots and records every root that contains each path, including nested roots. `os` groups paths that refer to the same underlying file. It uses the device and inode on Linux and the volume and file ID on Windows. The scan skips symbolic links and reparse points. If zipdupes cannot read an archive, it issues a warning and skips that archive.

By default, zipdupes computes whole-file hashes for files that share a size with another file. With `--modify-from`, it considers only size groups that contain an archive it can modify. With `--hash-all`, it hashes every file. The `archive` module computes BLAKE3 hashes in 64 KiB chunks and shares parse results across files with the same hash.

To support ZIP64 and duplicate entry names, the parser reads the central directory in order. If the entry count or length disagrees with the end record, zipdupes leaves the archive unchanged. The same rule applies to directory entries with data and entries with conflicting type information. Regular files count even when they contain 0 bytes. A nested ZIP counts as one file. Encrypted archives qualify only for whole-file matches.

For each combination of CRC32 and uncompressed size, `compare` lists the archive IDs and counts occurrences in each archive. For each candidate pair, it sums the smaller count for each key to get the number of shared entries. With `--ignore-multiplicity`, search results count each key present in an archive once. Plans for changes still compare the number of occurrences. If the shared count equals both totals, the archives have the same contents. If it equals only one total, the other archive contains that archive's contents. When checking containment across multiple archives, zipdupes uses one path per underlying file. It does not search for the smallest combination of archives.

Let E be the total number of entries, d the number of archives containing a given key, and k the number of candidates for the current archive. Building the index takes O(E) time on average. Only archives that zipdupes can modify start comparisons. Protected archives remain in the index as potential matches. If m of the d archives can start comparisons, the key yields at most m(d−m) + m(m−1)/2 candidate pairs. Without a restriction, m = d.

For each starting archive, zipdupes sums shared entry counts and bytes per candidate directly from the index. It subtracts these sums from each archive's totals to find the counts and bytes unique to each side. Sorting candidate IDs takes O(k log k) time and preserves output order. The index retains even the most frequent keys. A normal search keeps the parse results, the index, and a reusable array with one slot per archive in memory. It streams results as it finds them. If every archive contains the same cover image, output grows quadratically. Checking containment across multiple archives also requires memory for the list of archives to keep.

Candidate searches do not decompress entries. Full verification checks the size, CRC32, and BLAKE3 hash as it decompresses each entry. It never needs to store the entire decompressed file in memory or in a temporary file. Each archive can contain up to 1 million entries with a combined name length of up to 64 MiB. Full verification limits uncompressed data to 4 GiB per file and 8 GiB per archive. The index as a whole has no fixed memory limit. The concurrency setting limits how many archives zipdupes reads at once.

## Settings

zipdupes loads [user settings](cli.en.md#settings) before opening the database. It does not read settings from the current directory. A settings file in a folder you search therefore cannot change the index location or which archive zipdupes keeps.

## Index and history

### Index database location and what `apply` runs

Unless you specify `--db` or set `database.path`, zipdupes uses the same SQLite file regardless of which folders you search.

| Environment | Default path |
|---|---|
| Linux with `XDG_DATA_HOME` set | `$XDG_DATA_HOME/zipdupes/index.sqlite3` |
| Linux with `XDG_DATA_HOME` unset | `~/.local/share/zipdupes/index.sqlite3` |
| Windows | `%LOCALAPPDATA%\zipdupes\index.sqlite3` |

A normal search updates the index and leaves any saved plan intact. `find --dry-run` also saves the verified plan in the same database, even when you export the list with `--format csv`. If there are no targets, it saves an empty plan so `show` can report the result. It saves no plan if any operation requires interactive confirmation. With `find --no-db`, zipdupes keeps the index and plan in memory only.

**With no arguments, `zipdupes apply` reads the plan from the database at `database.path` and runs all remaining operations without prompting.** If that setting is empty, it uses the default database. It does not read a CSV file. If you used `--db PATH` for the dry run, specify the same file for `show` and `apply`. Use `zipdupes show` to check the targets before you proceed.

`apply --csv PATH` selects only the rows in the CSV file from the saved deletion plan. zipdupes reads the writable roots and verification hashes from the database, so a CSV file alone cannot replace a missing plan.

### SQLite schema and history

The `db` module tracks the SQLite schema version in `user_version`. Initialization upgrades version 0 to version 1 in a single transaction. The module rejects unknown versions. Most commands take an exclusive lock on a file next to the database. `show` opens the database for reading only and takes a shared lock if the lock file exists. A lock conflict stops the command. Writes use write-ahead logging (WAL). Keep the database on local storage because network storage may not guarantee locking.

| Tables | Data |
|---|---|
| paths, path_roots | OS-specific path, file identity, last check time, and input roots where the scan found the path |
| files, file_hashes | File size, modification time, change time, and any whole-file hash already computed |
| contents, content_invalid | Parse status and errors |
| entries, entry_strong | Sequence number, display name, CRC32, uncompressed size, and any strong hash already computed for each regular file |
| scans | Scan start time, scope, and completion status |
| baselines | Approved hash for each path |
| verifications, verification_errors | Verification time, result, and errors |
| saved_plan | Plan creation time, input directories, writable roots, and pending operations |
| operations, destinations, pending_links | Operation time, target, file identity, status, destinations, and temporary link names |

`history::init` adds `saved_plan` to existing databases and keeps `user_version` at 1. Each database holds at most one plan. When you run `find` with `--dry-run`, `--auto`, or `--interactive`, zipdupes discards the previous plan in that database before scanning.

At the start of a scan, zipdupes records `started` in `scans`. Once the scan and any required decompression checks finish, it records `partial` if there were warnings or `complete` otherwise. If the scan or a decompression check fails or stops early, the status remains `started`. Saving the plan and running file operations have no effect on the scan status, even if those steps fail.

zipdupes reuses a previous result when the file ID, size, modification time, and change time all match. It rereads the file if a rename or a new link changes the change time. If zipdupes cannot obtain a file ID, it rereads the archive on every scan. It excludes that archive from changes, combined containment checks, and baseline registration. Normal searches leave verification baselines unchanged. The `verify` command reads the current file data and compares it with the recorded baseline. The first `db prune` creates an index on `paths.file_id` to look up remaining paths for each file. The command preserves baselines and operation history.

On Linux, an SMB client may assign a new inode number to the same path. In that case, zipdupes checks the path and rereads the archive only if the device remains the same and the link count stays at 1. The size, modification time, change time, and allocated space must also match. If a previous whole-file hash exists, zipdupes checks it. Otherwise, it compares the entry list at the previous verification level. A candidate match alone never authorizes deletion.

When checking a saved plan before execution, zipdupes checks both the files to change and the files to keep. If an inode number has changed, it compares the file's whole-file hash with the hash in the plan. It cancels the operation if attributes change during verification or if the inode number changes after the preflight check.

## File operations and recovery

For archives with identical contents, `planner` directs each edge toward the archive with higher retention priority. For strict containment, the edge points from the smaller collection of entries to the larger one. Protected archives have no outgoing edges. These rules prevent cycles, so following the edges leads to the final archive to keep. The planner passes the plan to `execute` after comparing all candidates. In interactive mode, every occurrence of a path shares the same selection.

The `execute` module checks the entire plan for duplicate targets, violations of input root restrictions, and overlap between targets and archives to keep. It rejects plans with any of these conflicts. Immediately before each operation, it checks both paths, file identities and metadata. It recomputes both whole-file BLAKE3 hashes and compares them with the plan. Discarding unique content in a partial match requires separate confirmation for each archive. Saving a plan does not preserve that approval.

When building a plan, zipdupes decompresses and checks unencrypted candidates. For exact matches, it skips decompression during execution if both whole-file hashes match the same verified value. For other matches, it compares the counts of each pair of uncompressed size and entry hash. If several operations share an archive to keep, zipdupes retains its verified entry hashes and sizes until the last use in that run. Each use still requires a fresh whole-file hash check.

On Linux, zipdupes checks the owner, group, mode, and extended attributes. On Windows, it checks the owner, DACL, and named streams. Hard link replacement requires one writable input root. The planner chooses an archive to keep in the same directory as the target. To replace a target, zipdupes creates a temporary link in the target directory and verifies that the link points to the same file as the archive to keep. It then replaces the target with `rename`. If replacement fails, zipdupes never falls back to deletion. To quarantine a file, zipdupes creates a hard link without overwriting any existing file. It verifies the file identity before removing the original name.

zipdupes records each planned operation in the database before changing files. A subsequent transaction records completion. The next time a command other than `show` opens the database, `history` checks file identities for unfinished operations and records the outcomes without repeating the operations. It removes a leftover temporary link only if the location, name, and file identity match and the archive to keep still refers to that file. If the state is unclear after a quarantine, inspect the original path and the quarantine path. After a hard link replacement, inspect the target and the archive to keep.

Each replacement relies on the operating system's atomic rename. zipdupes cannot prevent another process from writing to a file immediately after verification. It cannot guarantee atomicity across multiple operations or across the file system and the database. An interruption during quarantine may leave both names in place. Space estimates count logical size and allocated space only when a file loses its last link. Compression, shared blocks, and snapshots may cause actual free space to differ.

## License

zipdupes uses the MIT license because it allows redistribution and modification and keeps the terms for distributing a single binary short. Each dependency retains its own license.
