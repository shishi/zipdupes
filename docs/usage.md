# zipdupes 利用ガイド

[English](usage.en.md)

## インストール

### Nix でインストールする

Linux（x86_64・ARM64）で Nix の `nix-command` と `flakes` を有効にし、リポジトリ直下で実行します。

```sh
nix profile add .
```

インストールせずに試すには、`A` と `B` を調べたいフォルダーに置き換えて `nix run . -- A B` を実行します。開発には [Nix の開発環境](testing.md#nix-の開発環境)を使えます。

### 配布ファイルとソースからのインストール

GitHub Release から OS と CPU に合う zip を取得して展開し、SHA256SUMS で SHA-256 を照合してから、次の名前で PATH の通った場所に配置します。

- Linux x86_64・ARM64 では、CPU に合う glibc 静的リンク版を `zipdupes` として保存し、実行権限を付けます。
- Windows x86_64 では、Windows 版を `zipdupes.exe` として保存します。

ソースからは Rust stable と C コンパイラーで `cargo build --release --locked` を実行します。配布用のビルドには[配布手順](release.md)の設定を使います。

Windows の PowerShell では次のように実行できます。

```powershell
zipdupes.exe find A B --format json
```

## 設定を変更する

1. `zipdupes settings` を実行します。書庫も索引 DB も開かずに設定できます。対話一覧からは `p` で開けます。
2. ↑↓ で項目を選び、←→ で選択肢を切り替えます。
3. 数値やパスは Enter で編集します。Ctrl+U で入力欄を空にできます。もう一度 Enter を押すと値が確定し、Esc でその項目の編集を取り消せます。
4. 設定画面で `s` を押すと保存され、次回起動から反映されます。保存せずに閉じるには Esc を押します。

言語をすぐに切り替えるには、対話一覧で `l`（小文字のエル）を押します。保存できなかった場合は一覧に理由が表示されます。

[設定の一覧と保存先](cli.md#設定)と、項目ごとに説明を添えた[推奨設定](../zipdupes.toml)もご覧ください。

予行後に `database.path` を変えると、`show` と `apply` が別の計画を読む場合があります。確認した計画を使うには、予行時の DB を `--db` で指定してください。

## 結果の読み方

通常検索では書庫内のファイル名・格納順・圧縮率を無視し、CRC32 と展開後のサイズから候補を探します。同じ内容が何回入っているかも数えます。異なる内容でも CRC32 とサイズが一致する場合があるため、候補の表示だけで削除を判断しないでください。

次の例では A と B の間だけを比較し、候補の中身を展開して照合します。

```sh
zipdupes find A B --cross-only --verification full --format json
```

| 分類 | 意味 |
|---|---|
| `IDENTICAL` | 書庫全体の BLAKE3 ハッシュが一致 |
| `EQUIVALENT` | 書庫内のファイルの内容が一致。既定では出現回数も一致 |
| `SUBSET` | 左の書庫の内容がすべて右の書庫に含まれる |
| `UNION_SUBSET` | 複数の書庫を合わせると対象の内容をすべて含む |
| `PARTIAL` | 共通のファイルがあり、両方に固有のファイルもある |
| `DISJOINT` | 共通のファイルがない。書庫が 2 件のときだけ表示 |
| `HARDLINKED` | 同じファイル実体を指す別のパス |

## 削除や置換の前に

削除はごみ箱を経由しません。バックアップを取り、書庫を更新するほかのプログラムを止めてください。[削除の予行](cli.md#一覧を保存する)で「対象」と「残す書庫」の両方を確認します。出力先に既存ファイルを指定すると、シェルの `>` がそのファイルを上書きします。

操作の直前に対象と保存側の両方を読み直し、実体・更新情報と書庫全体の BLAKE3 を照合します。完全一致なら再展開を省きます。内容一致や包含では、展開時に CRC と BLAKE3 を検証します。同じ実行中に保存側の書庫全体のハッシュが再び一致した場合は、検証済みの内容を再利用します。包含の場合、内容が他方にすべて含まれる書庫だけが削除候補です。部分重複と複数書庫による包含は自動変更しません。

ハードリンク化すると内容と属性を共有し、一方の書き換えが他方にも反映されます。内容一致を許可すると内部名・構成・圧縮方式も保存側に変わります。保護側でもリンク数と変更時刻は変化します。

## 保存した計画を確認する

予行と同じ DB で次のコマンドを実行します。予行で `--db` を指定した場合は、同じパスを指定してください。

```sh
zipdupes show
```

[`show`](cli.md#保存した計画を表示する) は書庫を読み直さずに、残りの操作と削減見込み容量を表示します。予行後に書庫が変わっていないか確かめるには、`zipdupes apply --dry-run` を使います。

## CSV で削除対象を選ぶ

[削除の予行](cli.md#一覧を保存する)で `zipdupes-deletions.csv` を作ります。予行から実行まで自分で管理する同じ DB を使ってください。CSV を `zipdupes-batch.csv` にコピーし、見出しと今回削除する行だけを残します。各列の値は変えないでください。

まず、書庫を変更せずに選んだ行を再検証します。

```sh
zipdupes apply --csv zipdupes-batch.csv --dry-run
```

「対象」と「残す書庫」を確認してから次のコマンドを実行します。選んだ書庫を確認なしで削除します。

```sh
zipdupes apply --csv zipdupes-batch.csv
```

未実行の行があれば、次のコマンドで `zipdupes-batch.csv` を上書きできます。次に削除する行と見出しだけを残してください。

```sh
zipdupes show --format csv > zipdupes-batch.csv
```

**`--csv` を省くと残りの全件が対象になります。** CSV だけでは計画を復元できません。古い CSV を使う場合は予行をやり直し、選んだ行が新しい計画と一致することを確認してください。

## 索引と整合性の点検

既定の保存先は Linux の `$XDG_DATA_HOME/zipdupes/index.sqlite3`、未設定時は `~/.local/share/zipdupes/index.sqlite3`、Windows の `%LOCALAPPDATA%\zipdupes\index.sqlite3` です。NAS をマウントして使う場合は、共有フォルダーを入力に指定し、DB は実行する端末のローカルディスクに置きます。

索引には入力パスや書庫内のファイル名が残ります。CSV にもパスが含まれます。公開する作業フォルダーの外に保存し、共有前に内容を確認してください。

```sh
zipdupes scan A B --hash-all
zipdupes baseline accept A B
zipdupes verify A B --deep
zipdupes db stats
zipdupes db prune
```

書庫が正常なことを確認してから `baseline accept` で基準を登録します。`scan` は基準を作成・更新しません。以降は `verify` で差異を調べます。基準の更新を認めたときだけ `baseline accept` を再実行します。

## NAS で削除を予行する

NAS 上で直接実行する場合は、実行ファイルを置いたディレクトリに移動します。以下は Linux のシェルで `incoming` だけを削除対象にし、`library` を保護する例です。索引は同じディレクトリに保存し、次回も同じ `--db` を指定して再利用します。

```sh
./zipdupes find incoming library --modify-from incoming --action delete --dry-run --db ./zipdupes.sqlite3 --format csv --stats > "zipdupes-deletions-$(date +%Y%m%d-%H%M%S).csv"
```

同じディレクトリで削除予定の全件を再検証します。警告と CSV の内容を確認してください。

```sh
./zipdupes apply --db ./zipdupes.sqlite3 --dry-run
```

次のコマンドは確認なしで**残りの全件を削除します**。[CSV で選んだ行](#csv-で削除対象を選ぶ)だけを削除する場合は、再検証と実行の両方に `--csv zipdupes-batch.csv` を付けます。

```sh
./zipdupes apply --db ./zipdupes.sqlite3
```

## 制限とトラブルシューティング

- ZIP64、Stored、Deflate を扱います。分割・特殊エントリ・未対応圧縮は警告を確認してください。暗号化書庫は全体一致だけを比較します。空書庫は自動変更しません。
- 読めないファイルがある場合は権限を確認し、再走査してください。DB 使用中なら同じ DB を使う別処理の終了を待ちます。
- Linux の SMB 共有で inode 番号だけが変わった場合、リンク数が 1 の書庫を再検証します。再読み込みの分だけ時間がかかります。走査中に書庫が変わると、zipdupes は警告を表示してその書庫を比較から外します。`--stats` の `paths` と `warnings` を確認し、想定件数に足りなければ削除や置換を見合わせてください。
- 置換を拒否された場合はファイルシステム、権限、所有者と拡張属性を確認してください。隔離先は同一ボリュームの既存ディレクトリが必要です。
- 全書庫に共通の表紙がある場合、出力件数は書庫数の 2 乗に比例します。結果を保存するときは空き容量を確認してください。

[コマンドと出力](cli.md) · [設計と保証範囲](design.md) · [README](../README.md)
