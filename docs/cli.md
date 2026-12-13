# コマンドリファレンス

[English](cli.en.md)

## 検索と変更

`zipdupes [find] A [B ...]` は入力ディレクトリを再帰走査します。コマンド名と同名のディレクトリには明示的に find を付けます。オプションはコマンド名の後に置きます。明示しないフラグは無効です。

| オプション | 意味 |
|---|---|
| `--cross-only` | 所属する入力ルートが異なる組み合わせだけを出力 |
| `--include-hardlinks` | 同じ実体への別パスを HARDLINKED として表示 |
| `--ignore-multiplicity` | 検索では同一内容を 1 件と数える。変更の安全判定では回数を維持 |
| `--union-coverage` | 異なる実体の合計で覆える場合も検索 |
| `--no-partial` | 部分重複を表示しない |
| `--min-common N` | 共通件数の下限。既定 1 |
| `--min-overlap R` | 左右の包含率の大きい方の下限。0～1、既定 0 |
| `--min-jaccard R` | 共通数を和集合の件数で割った値の下限。0～1、既定 0 |
| `--verification MODE` | metadata と既定の on-delete は検索で中央ディレクトリを使用。full は候補の中身も照合。変更時は全モードで再検証 |
| `--format FORMAT` | text が既定。json は配列、jsonl は 1 行 1 結果、csv（別名 list）は見出し付き CSV |
| `--modify-from DIR` | 変更を許す入力ルート。複数回指定可。別名 `--delete-from`。未指定のルートにも属するパスは保護 |
| `--keep POLICY` | 既定の first は入力順。smallest と largest は書庫サイズ、oldest と newest は更新日時。保護を優先し、同順位は入力順・パス順 |
| `--action ACTION` | delete は削除、hardlink は保存先と実体を共有、quarantine は隔離 |
| `--quarantine-dir DIR` | 隔離時に必須。同一ボリュームの既存ディレクトリ。同名があれば停止 |
| `--allow-equivalent-hardlinks` | 内容一致でも置換を許可。内部名・属性などは保存側のものになる |
| `--interactive` | 端末で選択して確認 |
| `--auto` | 保護範囲と保存条件を満たす候補を一括処理 |
| `--dry-run` | 書庫を変えず計画と検証結果を確認。索引は更新 |
| `--plan PATH` | 新規ファイルに計画を保存。上書き不可 |

3 種類の下限はすべて PARTIAL にだけ適用します。変更モードでは action と modify-from が必要です。interactive・auto・plan はいずれか 1 つです。dry-run は実行より優先します。

### 比較する範囲を指定する

```sh
zipdupes find A B C --modify-from A --modify-from C --action delete --dry-run --format csv
```

この例では A と C だけを削除候補にします。A 内・C 内・A と C の重複に加え、A と B、C と B も比較します。B 内の重複は調べません。`--cross-only` を加えると、異なる入力にまたがる組だけを調べます。

`--modify-from` は検索だけでも比較範囲を絞ります。指定がなければ全入力を比較します。指定があれば、変更可能な書庫を少なくとも 1 つ含む組だけを調べます。複数書庫による包含では、変更可能な書庫を覆えるかどうかを調べます。保護側の書庫も保存先として使うので、全入力の走査は行います。

### 一覧を保存する

```sh
zipdupes find A B --format csv > zipdupes-pairs.csv
zipdupes find A B --modify-from A --action delete --dry-run --format csv > zipdupes-deletions.csv
```

通常検索では比較した組の分類・判定・書庫 A・書庫 B を出力します。複数の書庫で内容を補う `UNION_SUBSET` では、書庫 B の列にすべての保存先を JSON 配列で表示します。`--dry-run` または `--plan` を指定すると、検証が完了した計画の操作・分類・対象・残す書庫・対象サイズ（バイト）を出力します。対象サイズは実際に空く容量とは異なります。

一覧は UTF-8（BOM なし）の CSV で、行末は CRLF です。`--format list` も CSV を出力します。カンマや二重引用符を含む列は二重引用符で囲み、列内の二重引用符は重ねます。パス内のバックスラッシュ・タブ・改行・復帰は順に `\\`・`\t`・`\n`・`\r` と表示します。UTF-8 に変換できないバイトは `\xNN`（16 進数）で表します。対象が 0 件でも見出しを出力します。`--stats` の `results` は見出しを除いた行数です。`--interactive` や、実際に変更する `--auto` とは併用できません。警告や計画の説明は標準エラーに出ます。

### 対話操作

矢印と PageUp・PageDown で移動します。閉じた見出しにも移動できます。角括弧の左右のキーで横にスクロールします。Tab でグループを開閉し、s で並べ替えます。/ で検索し、n と N で次と前の一致に移動します。Space は個別選択、a は安全な候補の一括切り替えです。初期状態では安全な候補を選択済みです。

d で削除、h でリンク、v で隔離を選びます。切り替えても当初の計画にない候補は追加しません。Enter で確認してから y または Enter で決定します。Esc で戻り、一覧の q で中止します。部分重複には固有ファイルの一覧を確認後、書庫ごとに DELETE と入力します。

### 自動化

```sh
zipdupes find A B --modify-from A --action hardlink --plan zipdupes-links.json
zipdupes apply zipdupes-links.json --dry-run
zipdupes apply zipdupes-links.json
```

apply は計画内の変更権限を使用します。自分で保存して管理した計画だけを使ってください。署名機能はありません。保存先が消えた場合や書庫が更新された場合は新しい計画を作ります。

## 索引と検証

- `scan A [B ...]` は最新の解析結果を保存します。
- `baseline accept A [B ...]` は現在読める有効な書庫の全体ハッシュを基準に登録します。消失した書庫の基準は残ります。
- `verify A [B ...]` は全体を読み直します。`--deep` では内部 CRC も検証します。UNCHANGED は全体一致、MODIFIED は変更、MISSING は消失です。NEW は未登録、CORRUPTED は解析・整合性エラー、UNVERIFIED は検証不能です。未対応形式でも解析エラーになります。通常の UNCHANGED では内部の健全性を保証しません。
- `db stats` は実体数・パス数・エントリ数などを JSON で表示します。`db prune` は消失を確認したパスと参照のない実体を整理し、削除した行数を返します。

find・scan・verify・baseline accept は `--extensionless`（別名 `--detect-extensionless`）で拡張子のない ZIP も探します。`--hash-all` は全体ハッシュの計算対象を全件に広げます。`--rehash` はキャッシュを使用しません。verify と baseline accept は常に全件の全体ハッシュを再計算します。

共通の `--db PATH` はローカルの索引を指定します。find と apply では代わりに `--no-db` でメモリだけを使用できます。その場合は履歴も中断時の復旧情報も残りません。`--threads N` は正整数で既定は利用可能な CPU 数と 8 の小さい方です。`--stats` は走査後に標準エラーへ STATS と統計 JSON を出力します。`-h`・`--help` でヘルプ、`-V`・`--version` で版を表示します。

## データ形式

検索の各 JSON オブジェクトは以下のフィールドを持ちます。パスは表示用で、変換できない文字を置換します。削除スクリプトの入力には使わないでください。

| フィールド | 型と意味 |
|---|---|
| kind | [分類](usage.md#結果の読み方) の文字列 |
| left, right | パス文字列。SUBSET の left が含まれる側 |
| others | UNION_SUBSET の保存先パス配列。先頭は right。他は空配列 |
| candidate | 真なら CRC とサイズに基づく候補 |
| metrics | left・right・common・left_only・right_only は件数。common_bytes・left_bytes・right_bytes は共通・左固有・右固有の展開後バイト数。left_ratio・right_ratio・jaccard は 0～1 |

計画 JSON は version が 1、roots がパス配列、allowed が変更可能なルートの 0 始まりの番号配列です。action は操作名、allow_equivalent は真偽値です。quarantine は隔離先または null、operations は操作配列です。各操作は kind・target・keepers を持ちます。target と keepers の各要素は path・hash・stamp を持ちます。hash は BLAKE3 の 16 進文字列です。stamp は id 文字列と size・modified・changed・links・allocated の整数です。パスは Linux では元のバイト列、Windows では UTF-16LE のバイト列を整数配列にしたものです。

検索結果と一覧は標準出力、進捗・警告・計画の説明・診断は標準エラーです。終了コードは正常終了 0、実行エラー 1 です。引数の解析エラーでは 2、割り込みを検知した場合は 130 です。検証結果が MODIFIED でも照合自体が完了すれば 0 です。自動化では結果と警告も確認します。

## 統計の読み方

`db stats` の JSON の値は整数です。files は実体数、entries は内部ファイル数です。paths はパス数、path_roots はパスと入力ルートの対応数です。with_hash は全体ハッシュのある実体数、with_strong は強ハッシュのある内部ファイル数です。encrypted と invalid は暗号化・解析失敗の実体数、user_version はスキーマ版です。

`--stats` の paths は今回のパス数、cache_hits はキャッシュを使った実体数、warnings は初期走査と展開検証で出た警告の合計です。candidates は絞り込み前の候補ペア数、results は出力件数です。hashes は書庫と展開後ファイルのハッシュ計算回数、expanded は展開した項目数です。hash_bytes は全体ハッシュの読取バイト数、zip_bytes は ZIP 解析と展開の読取バイト数です。verify・scan・baseline accept では比較を行わないため candidates と results は 0 です。
