# コマンドリファレンス

[English](cli.en.md)

## 設定

[設定ファイルを編集する](usage.md#設定を変更する)と、次回起動から反映されます。zipdupes はこのファイルを読み取るだけです。

設定ファイルに構文エラーや既知の項目の値に誤りがある場合は、ファイルを直接修正してください。別の DB で処理を始めないよう、修正するまでヘルプとバージョン表示以外の操作を停止します。

設定が有効な場合は、コマンドラインで明示した値を優先します。指定がなければ保存した値を使い、保存した値もなければ下表の既定値を使います。保存した真偽値を今回だけ無効にするには、`--stats=false` のように等号で値を指定します。

設定ファイルはユーザー設定ディレクトリの `zipdupes.toml` です。Windows では `%LOCALAPPDATA%\zipdupes\zipdupes.toml` です。Linux では `~/.config/zipdupes/zipdupes.toml` です。`XDG_CONFIG_HOME` に絶対パスを指定した場合は `$XDG_CONFIG_HOME/zipdupes/zipdupes.toml` です。ファイルを直接編集する場合は UTF-8 で保存してください。

Windows では既定の `index.sqlite3` と同じフォルダーの `zipdupes.toml` を優先します。なければ旧 `%APPDATA%\zipdupes\zipdupes.toml` を読みます。どちらもなければ `%APPDATA%\zipdupes\zipdupes.ini` の `[display]` から `lang` だけを引き継ぎます。Linux では TOML がなければ設定フォルダーの `zipdupes.ini` から同じ項目を引き継ぎます。

推奨値のテンプレートは[リポジトリ直下の zipdupes.toml](../zipdupes.toml)です。必要な値をユーザー設定ファイルへコピーしてください。カレントディレクトリの `zipdupes.toml` は自動では読みません。パスには単一引用符を使えます。たとえば `path = 'C:\Data\zipdupes\index.sqlite3'` のように書きます。

| 設定 | 意味と値 | 対応するオプション |
|---|---|---|
| `display.lang` | 表示言語。`en` は英語、`ja` は日本語。既定は `en` | `--lang en`・`--lang ja` |
| `display.sort` | 対話一覧の初期順。`path`・`size`（大きい順）・`kind`。既定は `path` | `find --sort` |
| `display.stats` | 統計を標準エラーへ出すかどうか。既定は無効 | `--stats` |
| `database.path` | 索引 DB。空欄なら標準の DB。指定する場合はローカルの絶対パス | `--db`・`--no-db` |
| `performance.threads` | 並列数。`auto` は利用可能な CPU 数と 8 の小さい方。固定する場合は引用符なしの正の整数 | `--threads` |
| `search.extensionless` | 拡張子のない ZIP も探すかどうか。既定は無効 | `--extensionless` |
| `search.include_hardlinks` | 同じ実体への別パスも表示するかどうか。既定は無効 | `--include-hardlinks` |
| `search.no_partial` | 部分重複を隠すかどうか。既定は無効 | `--no-partial` |
| `search.union_coverage` | 複数の書庫を合わせた包含も調べるかどうか。既定は無効 | `--union-coverage` |
| `search.min_common` | 共通ファイル数の下限。既定は 1 | `--min-common` |
| `search.min_overlap` | 左右の包含率の大きい方の下限。範囲は 0 から 1。既定は 0 | `--min-overlap` |
| `search.min_jaccard` | 共通件数を和集合の件数で割った値の下限。範囲は 0 から 1。既定は 0 | `--min-jaccard` |
| `verification.mode` | 検索時の検証方法。`metadata`・`on-delete`・`full`。既定は `on-delete` | `--verification` |
| `operation.keep` | 残す書庫の優先条件。`first`・`smallest`・`largest`・`oldest`・`newest`。既定は `first` | `--keep` |
| `operation.quarantine_dir` | 隔離先。空欄または絶対パス。既存フォルダーを指定します | `--quarantine-dir` |
| `operation.remove_empty_dirs` | 書庫の削除で空になった親フォルダーを削除するかどうか。既定は無効 | `--remove-empty-dirs` |

`database.path` を変えると、次回起動から別の DB を使います。`show` と `apply` は予行と同じ DB を読む必要があります。計画が残っている間は設定を変えないか、`--db` で同じパスを明示してください。`--db` と `--no-db` は `database.path` より優先します。

自動実行（`--auto`）と変更を許可する範囲（`--modify-from`）は実行ごとに指定します。操作（`--action`）と内容一致時のハードリンク置換の許可（`--allow-equivalent-hardlinks`）も保存できません。`operation.quarantine_dir` も隔離を有効にしません。隔離するには、起動時に `--action quarantine` を指定するか、対話一覧で `v` を押します。

表示言語は `--lang ja`（日本語）か `--lang en`（英語）でも指定できます。たとえば `zipdupes --lang ja --help` で日本語の説明を表示します。オプションも設定もなければ、OS の言語にかかわらず英語です。

日本語表示では、`verify` の判定も日本語になります。たとえば `MODIFIED` は「変更あり」と表示されます。スクリプトで英語の判定を読み取る場合は `--lang en` を使ってください。

表示言語を変えても CSV・JSON・JSONL の出力は変わりません。CSV の見出しや「削除」などの値は英語表示でも日本語のままです。

## 検索と変更

`zipdupes [find] A [B ...]` は入力ディレクトリを再帰走査します。コマンド名と同名のディレクトリを検索するには、`zipdupes find apply` のように `find` を明示します。共通オプションはコマンド名の前にも置けます。ただし、`apply` を実行する場合や同名のパスがある場合は、`zipdupes apply --db state.db` のようにコマンド名を先頭に置きます。設定に対応するオプションを明示しない場合は、設定値を使います。設定に対応しないフラグは明示した場合だけ有効です。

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
| `--sort ORDER` | 対話一覧の初期順。`path`・`size`（大きい順）・`kind`。既定は `display.sort` の設定 |
| `--modify-from DIR` | 変更を許す入力ルート。hardlink は 1 回だけ指定。ほかの操作では複数回指定可。別名 `--delete-from`。未指定のルートにも属するパスは保護 |
| `--keep POLICY` | 既定の first は入力順。smallest と largest は書庫サイズ、oldest と newest は更新日時。保護を優先し、同順位は入力順・パス順 |
| `--action ACTION` | delete は削除、hardlink は残す書庫と実体を共有、quarantine は隔離 |
| `--quarantine-dir DIR` | 隔離先はこのオプションか `operation.quarantine_dir` で指定。同一ボリュームの既存ディレクトリ。同名があれば停止 |
| `--allow-equivalent-hardlinks` | 内容一致でも置換を許可。内部名・属性などは残す書庫のものになる |
| `--interactive` | 端末で選択して確認 |
| `--remove-empty-dirs` | 削除で空になった親フォルダーを順に削除。最も近い入力ルートは残す |
| `--auto` | 保護範囲と保存条件を満たす候補を一括処理 |
| `--dry-run` | 書庫を変更せずに検証し、索引を更新して計画を DB に保存 |

3 種類の下限はすべて `PARTIAL` にだけ適用します。変更モードでは `--action` と `--modify-from` が必要です。`--interactive` と `--auto` は併用できません。`--dry-run` は実行より優先します。

### 比較する範囲を指定する

```sh
zipdupes find A B C --modify-from A --modify-from C --action delete --dry-run --format csv
```

この例では A と C だけを削除候補にします。A 内・C 内・A と C の重複に加え、A と B、C と B も比較します。B 内の重複は調べません。`--cross-only` を加えると、異なる入力にまたがる組だけを調べます。

`--modify-from` は検索だけでも比較範囲を絞ります。指定がなければ全入力を比較します。指定があれば、変更可能な書庫を少なくとも 1 つ含む組だけを調べます。複数書庫による包含では、変更可能な書庫を覆えるかどうかを調べます。保護側の書庫も残す書庫の候補に使うので、全入力の走査は行います。

### 同じフォルダー内の書庫をハードリンクに置き換える

```sh
zipdupes find A B --modify-from A --action hardlink --dry-run --format csv
```

A と B を検索し、A の直下と各サブフォルダーで、それぞれ同じフォルダーにある書庫だけを置換候補にします。A と B の間や、A の中の別々のフォルダーをまたぐ組は候補にしません。既定では書庫全体がバイト単位で一致する場合に限ります。

`--modify-from` が 1 回でなければ検索前に停止します。対話中に変更先が複数ある状態で `h` を押すとエラーで終了し、`t` で操作を切り替えるとハードリンクを飛ばします。以前に保存した計画も `apply` で同じ制限を確認します。

### 一覧を保存する

```sh
zipdupes find A B --format csv > zipdupes-pairs.csv
zipdupes find A B --modify-from A --action delete --dry-run --format csv > zipdupes-deletions.csv
```

通常検索では比較した組の分類・判定・書庫 A・書庫 B を出力します。複数の書庫で内容を補う `UNION_SUBSET` では、書庫 B の列に内容を補う書庫をすべて JSON 配列で表示します。`--dry-run` を指定すると、検証が完了した計画の操作・分類・対象・残す書庫・対象サイズ（バイト）を出力します。対象サイズは実際に空く容量とは異なります。

`--verification full` を指定せずに CSV で削除を予行すると、完全一致・内容一致・包含の可能性がある組だけを展開して検証します。この場合、`--stats` の `candidates` は展開前の候補ペア数です。展開しない書庫では、内部ファイルの破損による警告は出ません。たとえば、部分重複しかない場合や、2 書庫に共通の内容がない場合です。同じ実体への別パスしか見つからない場合も同様です。

検索候補を通常どおり展開して検証するには `--verification full` を指定してください。候補に限らず、暗号化されていない書庫の内部 CRC を検査するには `verify --deep` を使います。

一覧は UTF-8（BOM なし）の CSV で、行末は CRLF です。`--format list` も CSV を出力します。カンマや二重引用符を含む列は二重引用符で囲み、列内の二重引用符は重ねます。パス内のバックスラッシュ・タブ・改行・復帰は順に `\\`・`\t`・`\n`・`\r` と表示します。UTF-8 に変換できないバイトは `\xNN`（16 進数）で表します。対象が 0 件でも見出しを出力します。`--stats` の `results` は見出しを除いた行数です。`--interactive` や、実際に変更する `--auto` とは併用できません。警告や計画の説明は標準エラーに出ます。

### 対話操作

矢印と PageUp・PageDown で移動します。閉じた見出しにも移動できます。角括弧の左右のキーで横にスクロールします。Tab でグループを開閉し、s で並べ替えます。/ で検索し、n と N で次と前の一致に移動します。Space は個別選択、a は安全な候補の一括切り替えです。初期状態では安全な候補を選択済みです。

d で削除、h でリンク、v で隔離を選びます。切り替えても当初の計画にない候補は追加しません。Enter で確認してから y または Enter で決定します。Esc で戻り、一覧の q で中止します。部分重複には固有ファイルの一覧を確認後、書庫ごとに DELETE と入力します。

## 保存した計画を表示する

`zipdupes show [--db PATH] [--format text|csv]` は、予行と同じ DB から未実行の操作だけを読み出します。書庫の再検証はしません。対象が 0 件の予行も保存されます。`show` は計画が 0 件であることを表示し、`show --format csv` は見出しだけを出力します。どちらも正常終了します。保存した計画がなければエラーになります。

- `text`（既定）では、計画の作成日時（UTC）と操作の種類を表示します。入力ディレクトリごとに変更対象か保護対象かを示し、変更する書庫と残す書庫を一覧にします。残りの件数と削減見込み容量（論理・物理）も表示します。分割して実行しても作成日時は変わりません。旧版の計画で日時の記録がない場合は作成日時が不明と表示します。
- `csv` では、[予行と同じ 5 列](#一覧を保存する)だけを出力します。作成日時や集計は含みません。

## 保存した計画を実行する

書庫の削除で空になったフォルダーも削除するには `zipdupes apply --remove-empty-dirs` を実行します。`find --action delete` の自動実行と対話操作でも指定できます。親を順にたどり、中身が残るフォルダーか入力ルートに着いたら止まります。もともと空だった別のフォルダーは残します。隔離とハードリンク置換は対象外です。

予行ではフォルダーを削除せず、この指定も計画に保存しません。`apply` は CSV で対象を絞る場合も含め、実行時の設定とオプションを使います。今回だけフォルダーを残すには `--remove-empty-dirs=false` を指定します。

`zipdupes apply [--db PATH] [--csv PATH] [--dry-run] [--remove-empty-dirs]` は、`find --dry-run` と同じ DB に残る操作を再検証します。自分で管理する DB だけを使ってください。`--csv` を省くと**残りの全件**が対象です。`--dry-run` を省くと確認なしで実行します。

計画が 0 件の場合、`apply --dry-run` は 0 件と表示して正常終了します。`apply` は実行対象がないことをエラーで知らせ、計画を残します。

DB に保存できる計画は 1 件です。`find` に `--dry-run`・`--auto`・`--interactive` のいずれかを指定すると、DB を開いた時点で前の計画を破棄します。新しい処理が失敗した場合や対象が 0 件の場合も、前の計画は使えません。通常検索では計画を保持します。対話での確認が必要な操作（`PARTIAL`・`UNION_SUBSET`）を含む予行では計画を保存しません。

- `apply --dry-run` は対象を再検証し、計画を保持します。
- `apply --csv PATH` は[削除計画の 5 列の CSV](usage.md#csv-で削除対象を選ぶ) だけを受け付けます。予行または `show --format csv` で出力してください。見出しと 1 行以上のデータを残してください。行の削除と並べ替えができます。削除は CSV の行順に進みます。各行は DB に残る削除予定と 5 列すべてが一致する必要があります。解析エラー・見出しの誤り・データ行なし・対象の重複・値の不一致のいずれかがあれば、書庫を削除する前に CSV 全体を拒否します。計画は残るので CSV を修正して再試行できます。
- 本実行では書庫の再検証前に計画を破棄します。成功すると選ばなかった操作だけを DB に保存し直します。再検証や実行に失敗すると計画は残りません。途中まで変更が済んでいる場合があるため、書庫を確認してから `find --dry-run` をやり直してください。

## 索引と検証

- `scan A [B ...]` は最新の解析結果を保存します。
- `baseline accept A [B ...]` は現在読める有効な書庫の全体ハッシュを基準に登録します。消失した書庫の基準は残ります。
- `verify A [B ...]` は全体を読み直します。`--deep` では内部 CRC も検証します。UNCHANGED は全体一致、MODIFIED は変更、MISSING は登録したパスにファイルがない状態です。NEW は未登録、CORRUPTED は解析・整合性エラー、UNVERIFIED は検証不能です。未対応形式でも解析エラーになります。通常の UNCHANGED では内部の健全性を保証しません。
- `db stats` は実体数・パス数・エントリ数などを JSON で表示します。`db prune` は消失を確認したパスと参照のない実体を整理し、削除した行数を返します。

find・scan・verify・baseline accept は `--extensionless`（別名 `--detect-extensionless`）で拡張子のない ZIP も探します。`--hash-all` は全体ハッシュの計算対象を全件に広げます。`--rehash` はキャッシュを使用しません。verify と baseline accept は常に全件の全体ハッシュを再計算します。

共通の `--db PATH` はローカルの索引を指定します。`find` に限り `--no-db` で索引をメモリ上だけに置けます。その場合は計画・履歴・中断時の復旧情報が残りません。`--threads N` は正整数で既定は利用可能な CPU 数と 8 の小さい方です。`--stats` は走査後に標準エラーへ STATS と統計 JSON を出力します。`-h`・`--help` でヘルプ、`-V`・`--version` で版を表示します。

## データ形式

検索の各 JSON オブジェクトは以下のフィールドを持ちます。パスは表示用で、変換できない文字を置換します。削除スクリプトの入力には使わないでください。

| フィールド | 型と意味 |
|---|---|
| kind | [分類](usage.md#結果の読み方) の文字列 |
| left, right | パス文字列。SUBSET の left が含まれる側 |
| others | UNION_SUBSET で内容を補う書庫のパス配列。先頭は right。他は空配列 |
| candidate | 真なら CRC とサイズに基づく候補 |
| metrics | left・right・common・left_only・right_only は件数。common_bytes・left_bytes・right_bytes は共通・左固有・右固有の展開後バイト数。left_ratio・right_ratio・jaccard は 0～1 |

検索結果・CSV・`show` の出力は標準出力に送ります。進捗・警告・実行時や予行時の計画の説明・診断は標準エラーに送ります。終了コードは正常終了 0、実行エラー 1 です。引数の解析エラーでは 2、割り込みを検知した場合は 130 です。検証結果が MODIFIED でも照合自体が完了すれば 0 です。自動化では結果と警告も確認します。

## 統計の読み方

`db stats` の JSON の値は整数です。files は実体数、entries は内部ファイル数です。paths はパス数、path_roots はパスと入力ルートの対応数です。with_hash は全体ハッシュのある実体数、with_strong は強ハッシュのある内部ファイル数です。encrypted と invalid は暗号化・解析失敗の実体数、user_version はスキーマ版です。

`--stats` の paths は今回のパス数、cache_hits はキャッシュを使った実体数、warnings は初期走査と展開検証で出た警告の合計です。candidates は絞り込み前の候補ペア数、results は出力件数です。hashes は書庫と展開後ファイルのハッシュ計算回数、expanded は展開した項目数です。hash_bytes は全体ハッシュの読取バイト数、zip_bytes は ZIP 解析と展開の読取バイト数です。verify・scan・baseline accept では比較を行わないため candidates と results は 0 です。
