# zipdupes

ZIP と CBZ を再帰的に調べ、重複や包含関係を見つけます。名前や圧縮方式が違っても中身を比較できます。標準では書庫を変更しません。ローカルの SQLite 索引を再利用できるので、NAS の定期点検にも使えます。

## インストールと最初の検索

Linux x86_64・ARM64 では対象 CPU の glibc 静的リンク版を `zipdupes`、Windows x86_64 では Windows 版を `zipdupes.exe` として PATH の通った場所に配置します。先に SHA-256 を照合してください。Linux では実行権限を付けます。ソースからは Rust stable と C コンパイラーで `cargo build --release --locked` を実行します。配布用のビルドには[配布手順](docs/release.md)の設定を使います。

`A` と `B` は入力ディレクトリです。初めに候補を見てから、必要な場合だけ展開して確かめます。

```sh
zipdupes A B
zipdupes find A B --cross-only --verification full --format json
zipdupes find A B --modify-from A --action delete --dry-run --format list > deletions.tsv
```

最後の例では書庫を変更せず、A の削除候補と残す書庫の一覧を `deletions.tsv` に保存します。B は保護されます。実際に操作する前にバックアップを取り、書庫を更新するほかのプログラムを止めてください。削除はごみ箱を経由しません。

## 分類と安全性

- `IDENTICAL` は書庫全体の BLAKE3 が一致します。`HARDLINKED` は同じ実体を指す別パスです。
- `EQUIVALENT` は中身が一致します。`SUBSET` は左の全内容が右に含まれます。`UNION_SUBSET` は複数の書庫を合わせた場合の包含です。
- `PARTIAL` は双方に固有のファイルが残ります。`DISJOINT` は共通ファイルがありません。後者は 2 書庫だけの照合で表示します。

通常検索はサイズが等しい書庫をハッシュ化し、中央ディレクトリの CRC32 と展開後サイズから転置索引を作ります。内部名・順序・圧縮率を無視し、出現回数を数えます。CRC32 は衝突するため「候補」だけで削除を判断しないでください。

変更時は対象と最終保存先の実体・更新情報・ハッシュを読み直します。内容比較では各ファイルを展開しながら CRC と BLAKE3 を検証します。包含なら小さい側だけが候補です。部分重複と複数書庫による包含は自動変更しません。

ハードリンク化すると内容と属性を共有し、一方の書き換えが他方にも反映されます。内容一致を許可すると内部名・構成・圧縮方式も保存側に変わります。保護側でもリンク数と変更時刻は変化します。

## 索引と整合性の点検

既定の保存先は Linux の `$XDG_DATA_HOME/zipdupes/index.sqlite3`、未設定時は `~/.local/share/zipdupes/index.sqlite3`、Windows の `%LOCALAPPDATA%\zipdupes\index.sqlite3` です。NAS をマウントしたディレクトリを A として指定し、DB はローカルに置きます。

```sh
zipdupes scan A B --hash-all
zipdupes baseline accept A B
zipdupes verify A B --deep
zipdupes db stats
zipdupes db prune
```

基準登録は信頼できる状態で実行します。`scan` は基準を作成・更新しません。以降は `verify` で差異を調べます。基準の更新を認めたときだけ `baseline accept` を再実行します。

PowerShell で A と B を検索する例です。

```powershell
zipdupes.exe find A B --format json
```

## コマンドと既定値

| コマンド | 用途とオプション |
|---|---|
| `[find] A [B ...]` | 全ルート内と相互を検索。`--cross-only`・`--include-hardlinks`・`--ignore-multiplicity`・`--union-coverage`・`--no-partial`・`--min-common 1`・`--min-overlap 0`・`--min-jaccard 0` |
| `find` の出力・検証 | `--format text`（json・jsonl・list）・`--verification on-delete`（metadata・full） |
| `find` の変更 | `--modify-from`（別名 `--delete-from`）・`--action`（delete・hardlink・quarantine）・`--quarantine-dir`・`--allow-equivalent-hardlinks`・`--keep first`（smallest・largest・oldest・newest） |
| `find` の実行 | `--interactive`・`--auto`・`--dry-run`・`--plan PATH`。既定は表示のみ |
| `apply PATH` | 計画を再検証して実行。`--dry-run` で確認のみ |
| `scan`、`verify`、`baseline accept` | 走査・基準照合・基準登録。`verify --deep` で内部も点検 |
| `db stats`、`db prune` | 件数の表示・消失したパスと孤立した実体の整理 |

入力ディレクトリを取るコマンドでは `--extensionless`（別名 `--detect-extensionless`）、`--rehash`、`--hash-all` を指定できます。共通の `--db PATH`、`--threads N`、`--stats` と検索・適用の `--no-db` もあります。並列度は利用可能な CPU 数と 8 の小さい方です。明記のないフラグは既定で無効です。`--help` と `--version` で使い方と版を確認できます。

## 制限とトラブルシューティング

- ZIP64、Stored、Deflate を扱います。分割・特殊エントリ・未対応圧縮は警告を確認してください。暗号化書庫は全体一致だけを比較します。空書庫は自動変更しません。
- 読めないファイルがある場合は権限を確認し、再走査してください。DB 使用中なら同じ DB を使う別処理の終了を待ちます。
- Linux の SMB 共有で inode 番号だけが変わった場合、リンク数が 1 の書庫を再検証します。再読み込みの分だけ時間がかかります。「走査中に変更されました」と表示された書庫は比較から外れます。`--stats` の `paths` と `warnings` を確認し、想定件数に足りなければ削除や置換を見合わせてください。
- 置換を拒否された場合はファイルシステム、権限、所有者と拡張属性を確認してください。隔離先は同一ボリュームの既存ディレクトリが必要です。
- 全書庫に共通の表紙がある場合、出力件数は書庫数の 2 乗に比例します。結果を保存するときは空き容量を確認してください。

[コマンドと出力](docs/cli.md) · [設計と保証範囲](docs/design.md) · [検証と測定](docs/testing.md) · [配布手順](docs/release.md) · [変更履歴](CHANGELOG.md)

[MIT ライセンス](LICENSE) で配布します。
