# 変更履歴

[English](#changelog)

## 0.1.0（未公開）

- ZIP ファイルの重複検索、包含判定、SQLite 索引と基準照合を追加しました。
- 操作計画の保存と適用に対応しました。削除・隔離・ハードリンク置換を対話画面で選べます。
- `--modify-from` で比較範囲を絞り、検索結果や変更予定を CSV に出力できます。
- 別ボリュームへの隔離は予行と計画の保存時にも拒否します。対話画面には等価な書庫へのリンクを許可したかどうかを表示します。

## Changelog

[日本語](#変更履歴)

### 0.1.0 (unreleased)

- Find duplicate ZIP files and archives that contain other archives’ contents. Store the index in SQLite and check files against a baseline.
- Save and apply plans. Choose deletion, quarantine or hard link replacement in the interactive view.
- Limit comparisons with `--modify-from` and export search results or planned actions as CSV.
- Dry runs and saved plans now reject quarantine across volumes. The interactive view shows whether you allow hard links between equivalent archives.
