# 配布手順

1. Rust stable、C コンパイラーと Python 3 を用意し、[テスト](testing.md) を実行します。
2. Linux の各 CPU では musl の開発ツール、Windows では Visual Studio Build Tools を用意します。CI は Linux x86_64、Linux ARM64、Windows x86_64 でそれぞれ動作試験します。Windows の MSVC ビルドには `RUSTFLAGS=-C target-feature=+crt-static` を設定します。
3. [.github/workflows/check.yml](../.github/workflows/check.yml) の対象ごとにリリースビルドと実行試験を行います。GNU 版 Windows バイナリを使う場合は MinGW-w64 の静的 pthread ライブラリも必要です。
4. Linux は readelf で INTERP と NEEDED がないことを確認します。Windows は objdump で DLL 一覧を確認し、OS 標準以外の DLL があれば配布を止めます。
5. 成果物を CPU・OS 別の名前にして SHA-256 を計算します。各バイナリを新しい場所にコピーし、チェックサムと起動を確認します。
6. Cargo.lock に対して cargo audit と cargo deny list を実行します。依存ライブラリのライセンス文と著作権表示、LICENSE、変更履歴を添えます。実行試験が終わっていない対象をリリースしないでください。
