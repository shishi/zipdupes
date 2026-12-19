# 検証手順

[English](testing.en.md)

## Nix の開発環境

Linux（x86_64・ARM64）では、[Nix の設定](usage.md#nix-でインストールする)を済ませてリポジトリ直下で `nix develop` を実行します。Rust、Cargo、C コンパイラーでビルドできます。rustfmt・Clippy・rust-analyzer と Python 3 も使えます。

`nix flake check` はパッケージをビルドし、Rust のテストと実行ファイルのバージョン確認を行います。Nix の隔離環境では拡張属性を読み取れない場合があるため、同じ所有者のファイルをハードリンクにできるか確かめるテストを 1 件除外しています。

このテストも含めて確認するには、拡張属性を読み取れる環境で `nix develop -c cargo test --locked` を実行します。

## 手動でテストする

Rust stable と Python 3.10 以降を使います。単体試験と統合試験の入力は一時ディレクトリで生成します。実データは指定しません。

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo build --release
cargo test --release scale_sparse -- --ignored
python3 tools/safety.py target/release/zipdupes
python3 tools/verify.py target/release/zipdupes
```

Windows では最後の 2 行の python3 を python に、実行ファイルを target/release/zipdupes.exe に置き換えます。配布物を試すときも末尾の実行ファイルを差し替えます。

| 試験 | 確認する結果 |
|---|---|
| archive | ZIP64・同名・空ファイル・暗号・特殊形式・非対応圧縮・CRC 不整合・展開上限 |
| compare | 多重集合・単純な全ペア比較との照合・部分重複の閾値・包含方向・複数実体の合算 |
| planner | 同値類・包含の連鎖と分岐・優先順位・保護側・空・破損書庫 |
| db・os | DB 初期化と再読込・失効・パス表現・実体識別・権限・拡張属性 |
| tui・cli | 共有選択・容量表示・基準の分離・残す書庫の消失時の中止 |
| csv_apply | CSV の行を選んで複数回に分けて削除・作成日時の維持と未実行分の CSV 再出力・重複や不一致の拒否・全件実行後の再利用拒否 |
| safety.py | 同じ CRC32・サイズで内容の異なる実データ・削除・残存内容・リンク数・置換・隔離・予行後に書庫が変わった場合の削除拒否・基準照合 |
| verify.py | しきい値・並列度や DB の有無によらず予行の CSV が一致・同サイズ変更・改名・同名隔離拒否。Linux ではロック・権限・リンク・非 UTF-8 も確認 |
| scale_sparse | 10 万書庫の合成メタデータから内容一致の 5 万組を検出 |

ZIP の生成には Python の zipfile と Rust の ZipWriter を使います。対話試験では次の手順で削除と中止を確認します。

1. 一時ディレクトリ内に A と B を作り、同じテスト用 ZIP を 1 つずつコピーします。
2. A と B の親ディレクトリで `zipdupes find A B --modify-from A --action delete --interactive` を実行します。
3. B が保護され、A の 1 件だけが削除対象に選ばれていることを確認します。
4. Esc で中止し、端末の入力とカーソルが元に戻ることを確認します。
5. 同じコマンドを再実行し、Enter の後に y を押します。A のコピーだけが削除され、B のコピーが残ることを確認します。

## 1 万書庫の測定

```sh
python3 tools/bench.py target/release/zipdupes --count 10000
```
