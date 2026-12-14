# zipdupes

[English](README.en.md)

ZIP ファイルをサブフォルダーまで検索し、名前や圧縮方式が違っても中身の重複を調べます。

## 使い方

[インストール](docs/usage.md#インストール)後、`A` と `B` を調べたいフォルダーに置き換えてください。

### 重複を探す

フォルダーは 1 つから指定できます。

```sh
zipdupes A B
```

### 内容が一致する書庫や別の書庫に含まれる書庫を検索してすぐに削除する

次の 2 つの `find` コマンドでは、A 内と A・B 間で書庫を比較します。削除対象は A の書庫だけです。B 内だけの重複は調べません。残す書庫にほかのファイルがあっても、A の書庫の中身がすべて含まれていれば削除対象になります。

**先にバックアップを取ってください。** `--auto` は検証を通った削除対象を確認なしで削除します。ごみ箱には移しません。削除対象を先に確認したい場合は、このコマンドを飛ばして次のドライランから始めてください。

```sh
zipdupes find A B --modify-from A --action delete --auto
```

### ドライランで削除対象を確認する

`--dry-run` は書庫を変更せず、削除計画を索引 DB に保存します。対象が 0 件でも `zipdupes show` で結果を確認できます。削除対象と残す書庫を `zipdupes-deletions.csv` で確認してください。既存の同名ファイルは上書きされます。警告と集計は端末に表示されます。

```sh
zipdupes find A B --modify-from A --action delete --dry-run --format csv --stats > zipdupes-deletions.csv
```

### 保存した削除計画を実行する（apply）

`zipdupes apply` は [設定に応じた索引 DB](docs/design.md#索引と履歴) に現在保存されている計画を使います。CSV は読みません。別のフォルダーでドライランをやり直すと、前の計画は失われます。

次のコマンドは書庫を削除せずに再検証します。表示された削除対象と残す書庫が、先ほどのドライランで確認したものと一致するか確かめてください。

```sh
zipdupes apply --dry-run
```

**実行前にバックアップを取ってください。** 次のコマンドは `--csv` を指定していないため、計画に残る全件を確認なしで削除します。ごみ箱には移しません。CSV を編集しただけでは削除対象を絞れません。

```sh
zipdupes apply
```

[保存した計画を確認する](docs/usage.md#保存した計画を確認する) · [CSV で選んだ書庫だけを削除する](docs/usage.md#csv-で削除対象を選ぶ) · [NAS での実行例](docs/usage.md#nas-で削除を予行する) · [比較範囲の指定](docs/cli.md#比較する範囲を指定する) · [結果の読み方と注意点](docs/usage.md#結果の読み方) · [全コマンドとオプション](docs/cli.md) · [設定](docs/cli.md#設定)

[設計](docs/design.md) · [開発環境とテスト](docs/testing.md) · [配布手順](docs/release.md) · [変更履歴](CHANGELOG.md) · [MIT ライセンス](LICENSE)
