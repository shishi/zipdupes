import binascii
import json
import os
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

exe = Path(sys.argv[1]).resolve()


def write(path, *contents, prefix="p", compression=0):
    with zipfile.ZipFile(path, "w", compression=compression) as z:
        for i, data in enumerate(contents):
            z.writestr(f"{prefix}{i}", data)
    return path


def run(*args, fail=False):
    r = subprocess.run([exe, *args, "--lang", "en"], capture_output=True, timeout=10)
    assert (r.returncode != 0) == fail, (args, r.returncode, r.stderr)
    return r.stdout


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    a, b = root / "日本語", root / "B"
    a.mkdir()
    b.mkdir()
    x, y = a / "1.zip", b / "2.CBZ"
    db = root / "cache.db"
    find = ["find", a, b, "--db", db]
    change = [*find, "--modify-from", a, "--action"]
    delete = [*change, "delete"]
    link = [*change, "hardlink", "--auto"]
    apply = ["apply", "--db", db]
    u = b"collision-alpha-payload".ljust(48, b"-") + bytes.fromhex("33bb2b19")
    v = b"collision-beta-payload".ljust(48, b".") + bytes.fromhex("1cf8195c")
    assert len(u) == len(v) and u != v and binascii.crc32(u) == binascii.crc32(v)
    write(x, u)
    write(y, v)
    assert b"EQUIVALENT" in run(*find)
    assert b"EQUIVALENT" not in run(*find, "--verification", "full")
    run(*delete, "--auto", "--verification", "metadata")
    assert zipfile.ZipFile(x).read("p0") == u
    write(x, v, prefix="other/", compression=8)
    saved = y.read_bytes()
    run(*link, "--allow-equivalent-hardlinks")
    assert not x.samefile(y)
    y = y.rename(a / "0.CBZ")
    run(*link)
    assert not x.samefile(y)
    run(*link, "--allow-equivalent-hardlinks")
    assert x.samefile(y) and x.stat().st_nlink == 2
    assert b"HARDLINKED" in run(*find, "--include-hardlinks")
    x.unlink()
    shutil.copyfile(y, x)
    outside = root / "outside"
    os.link(x, outside)
    run(*link)
    assert x.samefile(y) and not outside.samefile(y) and outside.read_bytes() == saved
    x.unlink()
    shutil.copyfile(y, x)
    y = y.rename(b / "2.CBZ")
    run(*delete, "--dry-run")
    run("find", b, "--modify-from", b, "--action", "delete", "--dry-run", "--db", db)
    run(*apply, fail=True)
    assert x.exists()
    run(*delete, "--dry-run")
    run(*delete, root / "missing", "--dry-run", fail=True)
    run(*apply, fail=True)
    assert x.exists()
    run(*delete, "--auto", "--dry-run")
    assert x.exists()
    run(*apply, "--dry-run")
    assert x.exists()
    write(x, u)
    run(*apply, fail=True)
    assert zipfile.ZipFile(x).read("p0") == u
    shutil.copyfile(y, x)
    run(*delete, "--dry-run")
    run(*apply, "--dry-run")
    run(*apply)
    run(*apply, fail=True)
    assert not x.exists() and y.read_bytes() == saved
    write(x, u)
    write(a / "mid.zip", u, v)
    write(y, u, v, b"last")
    for i in range(3):
        shutil.copyfile(y, a / f"copy{i}.zip")
    run(*delete, "--auto")
    assert not list(a.iterdir())
    with zipfile.ZipFile(y) as z:
        assert [z.read(n) for n in z.namelist()] == [u, v, b"last"]
    shutil.copyfile(y, x)
    run(root, a, "--modify-from", a, "--action", "delete", "--auto", "--no-db")
    assert x.exists()
    q = root / "q"
    q.mkdir()
    run(*change, "quarantine", "--quarantine-dir", q, "--auto")
    assert not x.exists() and next(q.iterdir()).read_bytes() == y.read_bytes()
    run("baseline", "accept", a, b, "--db", db)
    assert b"UNCHANGED" in run("verify", a, b, "--deep", "--db", db)
    write(y, b"different")
    run("scan", a, b, "--hash-all", "--db", db)
    assert b"MODIFIED" in run("verify", a, b, "--db", db)
    y.unlink()
    run("db", "prune", "--db", db)
    assert b"MISSING" in run("verify", a, b, "--db", db)
    assert isinstance(json.loads(run(*find, "--format", "json")), list)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    a, b = root / "A", root / "B"
    a.mkdir()
    b.mkdir()
    x, y = a / "a.zip", b / "b.zip"
    write(y, "common")
    write(x, "common", "unique")
    raw = bytearray(x.read_bytes())
    raw[-14] = raw[-12] = 1
    x.write_bytes(raw)
    with zipfile.ZipFile(x) as z:
        assert z.read("p1") == b"unique"
    delete = [a, b, "--action", "delete", "--modify-from", a, "--auto", "--no-db"]
    run(*delete)
    assert x.exists(), "short directory count hid unique data"
    with zipfile.ZipFile(x, "w") as z:
        z.writestr("p0", "common")
        z.writestr("unique/", "payload")
    run(*delete)
    assert x.exists(), "directory with payload discarded"
    with zipfile.ZipFile(x, "w") as z:
        z.writestr("p0", "common")
        regular = zipfile.ZipInfo("unique\\")
        regular.create_system = 3
        regular.external_attr = 0o100644 << 16
        z.writestr(regular, "unique")
    run(*delete)
    assert x.exists()
    for right, prefix, method in [
        (["alpha", "beta"], "other", 0),
        (["alpha", "beta"], "folder/p", 0),
        (["alpha", "beta"], "p", 8),
        (["beta", "alpha"], "p", 0),
    ]:
        write(x, "alpha", "beta")
        write(y, *right, prefix=prefix, compression=method)
        assert b"EQUIVALENT" in run(a, b, "--no-db", "--verification", "full")
print("safety OK")
