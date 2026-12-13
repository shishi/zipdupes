# zipdupes

[English](README.en.md)

ZIP ファイルをサブフォルダーまで検索し、名前や圧縮方式が違っても中身の重複を調べます。以下の例では書庫を変更しません。

## 使い方

[インストール](docs/usage.md#インストール)後、`A` と `B` を調べたいフォルダーに置き換えてください。

### 重複を探す

フォルダーは 1 つから指定できます。

```sh
zipdupes A B
```

### A だけを削除対象にして予行する

削除候補と残す書庫の一覧を `zipdupes-deletions.csv` に保存します。既存の同名ファイルは上書きされます。

```sh
zipdupes find A B --modify-from A --action delete --dry-run --format csv --stats > zipdupes-deletions.csv
```

A 内と A・B 間を比較します。B は保護され、B 内だけの重複は調べません。予行で検証した計画は索引 DB に保存されます。警告と集計は端末に表示されます。

[保存した計画を確認する](docs/usage.md#保存した計画を確認する) · [CSV で選んだ書庫だけを削除する](docs/usage.md#csv-で削除対象を選ぶ) · [NAS での実行例](docs/usage.md#nas-で削除を予行する) · [比較範囲の指定](docs/cli.md#比較する範囲を指定する) · [結果の読み方と注意点](docs/usage.md#結果の読み方) · [全コマンドとオプション](docs/cli.md)

[設計](docs/design.md) · [開発環境とテスト](docs/testing.md) · [配布手順](docs/release.md) · [変更履歴](CHANGELOG.md) · [MIT ライセンス](LICENSE)
