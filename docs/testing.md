# 検証手順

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
| tui・cli | 共有選択・容量表示・基準の分離・保存先消失時の中止 |
| safety.py | 同じ CRC32・サイズで内容の異なる実データ・削除・残存内容・リンク数・置換・隔離・計画変更・基準照合 |
| verify.py | しきい値・並列度・DB 有無と計画の一致・同サイズ変更・改名・同名隔離拒否。Linux ではロック・権限・リンク・非 UTF-8 も確認 |
| scale_sparse | 10 万書庫の合成メタデータから内容一致の 5 万組を検出 |

ZIP の生成には Python の zipfile と Rust の ZipWriter を使います。対話試験では一時ディレクトリ A と B に同じ ZIP を置き、A だけ変更可能にして interactive で起動します。保護・保存先と選択件数を確認し、Esc の後に入力とカーソルが元に戻るか確かめます。再起動して Enter と y を押し、A だけが変わることを確認します。

## 1 万書庫の測定

```sh
python3 tools/bench.py target/release/zipdupes --count 10000
```
