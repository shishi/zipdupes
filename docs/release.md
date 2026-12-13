# 配布手順

zipdupes 本体は MIT ライセンスです。配布時は実行ファイルと同梱物をディレクトリごと渡します。LICENSE・CHANGELOG.md・licenses・SHA256SUMS とこの手順を含めてください。依存ライブラリにはそれぞれのライセンスが適用されます。

## ビルドと検査

Rust stable（rust-docs を含む）、C コンパイラー、Python 3.10 以降を用意します。Linux では glibc のヘッダーと静的ライブラリ、Windows では Visual Studio Build Tools を使います。Windows GNU 版を作る場合は MinGW-w64 と静的 pthread ライブラリが必要です。

リポジトリの `docs/testing.md` に従って試験し、`cargo audit` と `cargo deny list` で依存関係を確認します。CI（`.github/workflows/check.yml`）は Linux x86_64・ARM64 と Windows x86_64（MSVC）を対象とします。次は Linux x86_64 の例です。

```sh
python3 tools/build.py x86_64-unknown-linux-gnu
python3 tools/safety.py target/x86_64-unknown-linux-gnu/release/zipdupes
python3 tools/verify.py target/x86_64-unknown-linux-gnu/release/zipdupes
```

ビルド時にホーム、Cargo の保存先、作業ディレクトリのパスを置き換えます。バイナリに元のパスが残っていれば停止します。Linux では readelf で INTERP と NEEDED がないことを確認します。Windows では objdump で DLL を調べ、OS 標準以外のものがあれば配布を止めます。

## 同梱物の作成

Linux 版は GNU C Library（glibc）を静的リンクしています。使用した版のソースアーカイブとパッチ、著作権表示、GNU LGPL 2.1 の本文（COPYING.LIB）を専用の `glibc` ディレクトリに用意します。CI では libc6-dev と同じ版の Ubuntu ソースパッケージを取得します。

```sh
python3 tools/package.py x86_64-unknown-linux-gnu target/x86_64-unknown-linux-gnu/release/zipdupes dist glibc
```

出力先には新しいディレクトリを指定します。Windows MSVC 版では末尾の glibc を省きます。Windows GNU 版では同じ位置に MinGW-w64 と winpthreads のライセンスを集めたディレクトリを指定します。別の場所に展開して `sha256sum -c SHA256SUMS` と起動を確認します。実行試験を終えた対象だけを公開します。

## Linux 版の再リンク

Linux 版には glibc 一式と source.tar.gz を添えます。後者には zipdupes のソースと Cargo.lock のほか、依存クレートとビルドスクリプトが入っています。glibc の変更とそのデバッグに必要なリバースエンジニアリングを妨げません。

変更した glibc の静的ライブラリとヘッダーを使うよう C コンパイラーとリンカーを設定し、対象 CPU の Linux で次の手順を実行します。ARM64 のターゲット名は `aarch64-unknown-linux-gnu` です。

```sh
tar xzf source.tar.gz
cd zipdupes
CARGO_NET_OFFLINE=true python3 tools/build.py x86_64-unknown-linux-gnu
```

生成先は `target/<ターゲット名>/release/zipdupes` です。
