# Changelog

[日本語](CHANGELOG.ja.md)

## 1.0.0

- Find duplicate ZIP files and archives that contain other archives' contents. Store the index in SQLite and check files against a baseline.
- Dry runs save the verified plan in the database. Run `apply` for all pending changes or `apply --csv` to delete selected archives.
- Use `show` to view a saved plan without rechecking archives. Run `show --format csv` to export only pending operations.
- Recheck whole-file hashes for exact matches without decompressing the same archives again.
- Choose deletion, quarantine, or hard link replacement in the interactive view.
- Limit comparisons with `--modify-from` and export search results or planned actions as CSV.
- Dry runs reject quarantine across volumes. The interactive view shows whether you allow hard links between equivalent archives.
- Push a version tag to publish the three CI packages as a GitHub Release.
