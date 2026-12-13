import hashlib
import sys
import zipfile
from pathlib import Path

TARGETS = {
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
}


def archive(source, dest):
    target = source.name.removeprefix("zipdupes-")
    files = sorted(file for file in source.rglob("*") if file.is_file())
    names = {file.relative_to(source).as_posix() for file in files}
    executable = next(
        (name for name in (f"zipdupes-{target}", f"zipdupes-{target}.exe") if name in names),
        None,
    )
    if not target or executable is None or "SHA256SUMS" not in names:
        raise SystemExit(f"Incomplete package in {source}")
    listed = {}
    for line in (source / "SHA256SUMS").read_text().splitlines():
        if line:
            digest, _, name = line.partition("  ")
            if name in listed:
                raise SystemExit(f"Duplicate SHA256SUMS entry in {source}")
            listed[name] = digest
    if set(listed) != names - {"SHA256SUMS"}:
        raise SystemExit(f"SHA256SUMS does not cover {source}")
    with zipfile.ZipFile(dest, "w", zipfile.ZIP_DEFLATED) as package:
        for file in files:
            arcname = file.relative_to(source).as_posix()
            if arcname == "SHA256SUMS":
                data = (source / arcname).read_bytes()
            else:
                data = file.read_bytes()
                if hashlib.sha256(data).hexdigest() != listed[arcname]:
                    raise SystemExit(f"SHA-256 mismatch in {source}")
            info = zipfile.ZipInfo.from_file(file, arcname)
            info.compress_type = zipfile.ZIP_DEFLATED
            if arcname == executable:
                info.create_system = 3
                info.external_attr = 0o100755 << 16
            package.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)


def main(artifacts, out):
    sources = {
        path.name.removeprefix("zipdupes-"): path
        for path in Path(artifacts).glob("zipdupes-*")
        if path.is_dir()
    }
    if set(sources) != TARGETS:
        raise SystemExit(f"Expected packages {sorted(TARGETS)}, got {sorted(sources)}")
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    for target in sorted(sources):
        archive(sources[target], out / f"zipdupes-{target}.zip")


if __name__ == "__main__":
    main(*sys.argv[1:])
