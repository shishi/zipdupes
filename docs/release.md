# 配布手順

[English](#release-instructions)

zipdupes 本体は MIT ライセンスです。配布時は実行ファイルと同梱物をディレクトリごと渡します。LICENSE・CHANGELOG.md・licenses・SHA256SUMS とこの手順を含めてください。依存ライブラリにはそれぞれのライセンスが適用されます。

## ビルドと検査

Rust stable（rust-docs を含む）、C コンパイラー、Python 3.10 以降を用意します。Linux では glibc のヘッダーと静的ライブラリ、Windows では Visual Studio Build Tools を使います。Windows GNU 版を作る場合は MinGW-w64 と静的 pthread ライブラリが必要です。

リポジトリの `docs/testing.md` に従って試験し、`cargo audit` と `cargo deny list` で依存関係を確認します。CI（`.github/workflows/check.yml`）は Linux x86_64・ARM64 と Windows x86_64（MSVC）を対象とします。`v<version>` 形式の版タグを push すると、CI が Cargo.toml の版との一致を確認し、3 対象の同梱物を zip にして GitHub Release に付けます。次は Linux x86_64 の例です。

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

## GitHub Release への公開

1. Cargo.toml の版を更新し、`cargo update --workspace` で Cargo.lock の版も更新して、CHANGELOG.md から未公開の表記を外します。
2. 変更を commit して `v<version>` 形式の tag を付け、push します。
3. CI の 3 対象がすべて成功すると、`zipdupes-<target>.zip` が 3 件付いた GitHub Release を公開します。タグと Cargo.toml の版が一致しなければ公開しません。既に公開済みの Release は上書きしません。再作成する場合は、元のタグ push で動いた CI の実行を特定します。再実行できるのは元の実行から 30 日以内です。再実行できることを確認してから Release を削除し、その CI を再実行します。
4. 公開した zip を別の場所に展開し、`sha256sum -c SHA256SUMS` と起動を確認します。

## Linux 版の再リンク

Linux 版には glibc 一式と source.tar.gz を添えます。後者には zipdupes のソースと Cargo.lock のほか、依存クレートとビルドスクリプトが入っています。glibc の変更とそのデバッグに必要なリバースエンジニアリングを妨げません。

変更した glibc の静的ライブラリとヘッダーを使うよう C コンパイラーとリンカーを設定し、対象 CPU の Linux で次の手順を実行します。ARM64 のターゲット名は `aarch64-unknown-linux-gnu` です。

```sh
tar xzf source.tar.gz
cd zipdupes
CARGO_NET_OFFLINE=true python3 tools/build.py x86_64-unknown-linux-gnu
```

生成先は `target/<ターゲット名>/release/zipdupes` です。

## Release instructions

[日本語](#配布手順)

zipdupes uses the MIT license. Distribute the entire directory, including the executable, LICENSE, CHANGELOG.md, licenses, SHA256SUMS and these instructions. Each dependency retains its own license.

### Build and test

Install stable Rust with rust-docs, a C compiler and Python 3.10 or later. Linux builds need glibc headers and static libraries. Use Visual Studio Build Tools for Windows MSVC builds. Windows GNU builds need MinGW-w64 and the static pthread library.

Follow `docs/testing.en.md` in the repository. Check dependencies with `cargo audit` and `cargo deny list`. The CI workflow in `.github/workflows/check.yml` targets Linux x86_64, Linux ARM64 and Windows x86_64 (MSVC). When you push a version tag in `v<version>` form, CI checks that the tag matches the Cargo.toml version and attaches archives of all three packages to a GitHub Release. These commands build and test the Linux x86_64 executable.

```sh
python3 tools/build.py x86_64-unknown-linux-gnu
python3 tools/safety.py target/x86_64-unknown-linux-gnu/release/zipdupes
python3 tools/verify.py target/x86_64-unknown-linux-gnu/release/zipdupes
```

The build script remaps paths to your home, Cargo home and working directory. It stops if the executable still contains any of the original paths. On Linux, use readelf to check that the executable has no INTERP or NEEDED entries. On Windows, inspect the DLL list with objdump. Stop distribution if the executable requires any DLL outside the standard Windows installation.

### Package the release

The Linux executable links the GNU C Library (glibc) statically. In a dedicated `glibc` directory, place the matching source archive, patches, copyright notices and GNU LGPL 2.1 text (COPYING.LIB). CI downloads the Ubuntu source package that matches the installed libc6-dev version.

```sh
python3 tools/package.py x86_64-unknown-linux-gnu target/x86_64-unknown-linux-gnu/release/zipdupes dist glibc
```

Choose a new output directory. For Windows MSVC, omit the final glibc argument. For Windows GNU, replace it with the directory containing the MinGW-w64 and winpthreads licenses. Unpack the release in a new location, run `sha256sum -c SHA256SUMS` there and check that the executable starts. Publish only builds that pass their runtime tests.

### Publish a GitHub Release

1. Update the version in Cargo.toml, run `cargo update --workspace` to update the version in Cargo.lock, and remove the unreleased markers from CHANGELOG.md.
2. Commit the change, create a `v<version>` tag, and push the tag.
3. When all three CI targets succeed, CI publishes a GitHub Release with three archives named `zipdupes-<target>.zip`. It publishes nothing if the tag does not match the Cargo.toml version. It does not overwrite an already published release. To rebuild it, find the CI run that the original tag push started. GitHub allows a re-run only within 30 days of the original run. Confirm that you can still re-run it, delete the release, and then re-run it.
4. Download a published archive, unpack it in a new location, and run `sha256sum -c SHA256SUMS` and a startup check.

### Relink on Linux

Ship the glibc files and source.tar.gz with the Linux executable. The archive contains the zipdupes source code, Cargo.lock, dependency crates and the build script. You may modify glibc and reverse engineer the executable to debug those changes.

Configure your C compiler and linker to use the headers and static libraries from your modified glibc. Run the following commands on Linux on the target CPU. For ARM64, substitute `aarch64-unknown-linux-gnu` for the target name.

```sh
tar xzf source.tar.gz
cd zipdupes
CARGO_NET_OFFLINE=true python3 tools/build.py x86_64-unknown-linux-gnu
```

Find the executable at `target/<target>/release/zipdupes`.
