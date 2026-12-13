"""Build a static release and reject embedded local paths."""

import os
from pathlib import Path
import subprocess
import sys


def check_paths(exe, roots):
    data = exe.read_bytes().lower()
    for root in roots:
        for path in {str(root), root.as_posix()}:
            if any(path.lower().encode(codec) in data for codec in ("utf-8", "utf-16le")):
                raise SystemExit(f"Local build path in {exe.name}")


def main(target):
    home = Path.home()
    roots = [home, Path(os.environ.get("CARGO_HOME", home / ".cargo")), Path.cwd()]
    flags = ["-C", "target-feature=+crt-static"]
    for root, name in zip(roots, ["home", "cargo", "zipdupes"]):
        flags.append(f"--remap-path-prefix={root}=/{name}-src")
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    subprocess.run(["cargo", "rustc", "--release", "--locked", "--target", target, "--", *sys.argv[2:]],
                   env=env, check=True)
    exe = "zipdupes.exe" if "windows" in target else "zipdupes"
    check_paths(Path(os.environ.get("CARGO_TARGET_DIR", "target")) / target / "release" / exe, roots)


if __name__ == "__main__":
    main(sys.argv[1])
