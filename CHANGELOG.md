# 変更履歴

[English](#changelog)

## 0.1.0（未公開）

- ZIP ファイルの重複検索、包含判定、SQLite 索引と基準照合を追加しました。
- 予行で検証した計画を DB に自動保存します。`apply` で全件を実行するか、`apply --csv` で選んだ書庫だけを削除できます。
- `show` で書庫を再検証せずに保存した計画を確認できます。`show --format csv` で未実行の操作だけを出力できます。
- 完全一致の書庫は全体ハッシュを再照合し、操作時の再展開を省きます。
- 削除・隔離・ハードリンク置換を対話画面で選べます。
- `--modify-from` で比較範囲を絞り、検索結果や変更予定を CSV に出力できます。
- 別ボリュームへの隔離は予行でも拒否します。対話画面には等価な書庫へのリンクを許可したかどうかを表示します。
- CI が作る 3 対象の同梱物を、版タグの push で GitHub Release に公開します。

## Changelog

[日本語](#変更履歴)

### 0.1.0 (unreleased)

- Find duplicate ZIP files and archives that contain other archives’ contents. Store the index in SQLite and check files against a baseline.
- Dry runs save the verified plan in the database. Run `apply` for all pending changes or `apply --csv` to delete selected archives.
- Use `show` to view a saved plan without rechecking archives. Run `show --format csv` to export only pending operations.
- Recheck whole-file hashes for exact matches without decompressing the same archives again.
- Choose deletion, quarantine, or hard link replacement in the interactive view.
- Limit comparisons with `--modify-from` and export search results or planned actions as CSV.
- Dry runs reject quarantine across volumes. The interactive view shows whether you allow hard links between equivalent archives.
- Push a version tag to publish the three CI packages as a GitHub Release.
