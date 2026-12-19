"""Prepare the files for one tested release target in a new directory."""

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

from build import check_paths


def licenses(target, dest):
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--target", target, "--edges", "normal,build",
        "--prefix", "none",
    ], text=True)
    used = {tuple(line.split()[:2]) for line in tree.splitlines()}
    metadata = subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1"])
    for package in json.loads(metadata)["packages"]:
        name, version = package["name"], package["version"]
        if (name, "v" + version) not in used or name == "zipdupes":
            continue
        root = Path(package["manifest_path"]).parent
        if name == "winapi-x86_64-pc-windows-gnu":
            # The import libraries use the parent winapi crate's license.
            continue
        folder = dest / f"{name}-{version}"
        folder.mkdir(parents=True)
        for file in root.iterdir():
            if file.name.lower().startswith(("license", "licence", "copying", "notice", "unlicense")):
                if file.is_dir():
                    shutil.copytree(file, folder / file.name)
                else:
                    shutil.copy(file, folder)
        if not any(folder.iterdir()):
            raise SystemExit(f"Missing license for {name}")
    docs = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    shutil.copy(docs / "share/doc/rust/COPYRIGHT-library.html", dest)


def anonymous(info):
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    return info


def sources(dest):
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        (base / ".cargo").mkdir()
        for name in ("Cargo.toml", "Cargo.lock", "zipdupes.toml", "LICENSE"):
            shutil.copy(name, base)
        (base / "src").mkdir()
        for source in Path("src").glob("*.rs"):
            shutil.copy(source, base / "src")
        (base / "tools").mkdir()
        shutil.copy("tools/build.py", base / "tools")
        subprocess.run(["cargo", "vendor", "--locked", "--quiet", base / "vendor"],
                       check=True, stdout=subprocess.DEVNULL)
        config = ('[source.crates-io]\nreplace-with = "vendored"\n'
                  '[source.vendored]\ndirectory = "vendor"\n')
        (base / ".cargo/config.toml").write_text(config, encoding="utf-8")
        with tarfile.open(dest, "w:gz", compresslevel=1) as archive:
            archive.add(base, arcname="zipdupes", filter=anonymous)


def package(target, exe, out, runtime=None):
    out.mkdir()
    check_paths(exe, [Path.home(), Path.cwd()])
    shutil.copy(exe, out / ("zipdupes-" + target + exe.suffix))
    for file in ("LICENSE", "CHANGELOG.md", "CHANGELOG.ja.md", "docs/release.md", "docs/release.ja.md", "zipdupes.toml"):
        shutil.copy(file, out)
    licenses(target, out / "licenses")
    if "linux" in target:
        if not runtime or not (runtime / "COPYING.LIB").stat().st_size or not list(runtime.glob("*.tar.*")):
            raise SystemExit("Supply glibc sources and COPYING.LIB")
        shutil.copytree(runtime, out / "glibc")
        sources(out / "source.tar.gz")
    elif target.endswith("windows-gnu"):
        shutil.copytree(runtime, out / "licenses/mingw")
    with (out / "SHA256SUMS").open("w", encoding="utf-8", newline="\n") as sums:
        for file in sorted(out.rglob("*")):
            if file.is_file() and file.name != "SHA256SUMS":
                digest = hashlib.sha256(file.read_bytes()).hexdigest()
                print(digest, "  ", file.relative_to(out).as_posix(), sep="", file=sums)


if __name__ == "__main__":
    package(sys.argv[1], *map(Path, sys.argv[2:]))
