import csv
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

exe = Path(sys.argv[1]).resolve()


def run(*args, fail=False):
    r = subprocess.run([exe, *args, "--lang", "en", "--db", db], capture_output=True, timeout=20)
    assert (r.returncode != 0) == fail, (args, r.returncode, r.stderr)
    return r


def write(p, contents):
    with zipfile.ZipFile(p, "w") as z:
        for i, data in enumerate(contents):
            z.writestr(f"d/{i}", data)


def rows(*args):
    return json.loads(run("find", a, b, "--format", "json", *args).stdout)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    a, b, db = root / "a", root / "b", root / "db"
    a.mkdir()
    b.mkdir()
    x, y = a / "first.zip", b / "second.zip"
    write(x, ["one"])
    write(y, ["two"])
    assert rows()[0]["kind"] == "DISJOINT"
    write(y, ["one", "two"])
    assert rows("--min-common", "100")[0]["kind"] == "SUBSET"
    write(x, ["one", "three"])
    assert rows()[0]["metrics"]["left_bytes"] == 5
    assert rows("--no-partial") == []
    assert rows("--min-overlap", "0.51") == []
    assert rows("--min-jaccard", "0.34") == []
    assert run(a, b, "--modify-from", a, "--action", "delete", "--auto").returncode == 0
    assert x.exists() and y.exists()
    write(x, ["one", "one"])
    write(y, ["one"])
    assert rows()[0]["left"].endswith(y.name)
    assert rows("--ignore-multiplicity")[0]["kind"] == "EQUIVALENT"
    run(a, b, "--modify-from", a, "--action", "delete", "--auto", "--ignore-multiplicity")
    assert x.exists()
    write(x, ["one", "one", "two"])
    z = b / "third.zip"
    write(z, ["one", "two"])
    assert "UNION_SUBSET" in {r["kind"] for r in rows("--union-coverage")}
    base = rows("--threads", "1", "--rehash")
    assert base == rows("--threads", "4")
    assert base == json.loads(subprocess.check_output([exe, a, b, "--no-db", "--format", "json"]))
    assert sum(1 for line in run(a, a, b, "--format", "jsonl").stdout.splitlines()) == len(base)
    assert len(rows("--cross-only")) < len(base)
    extra = a / "copy.zip"
    shutil.copyfile(y, extra)
    change = [a, b, "--action", "delete", "--modify-from", a]
    preview = [*change, "--dry-run", "--format", "csv"]
    saved = run(*preview, "--threads", "1").stdout
    _, op = csv.reader(saved.decode().splitlines())
    assert op[:2] == ["削除", "IDENTICAL"]
    assert op[2].endswith(extra.name) and op[3].endswith(y.name)
    assert saved == run(*preview, "--threads", "4").stdout
    assert saved == subprocess.check_output([exe, *preview, "--no-db", "--threads", "3"])
    extra.unlink()
    shutil.copyfile(y, extra)
    x.unlink()
    write(x, ["one", "one", "two"])
    assert saved == run(*preview, "--threads", "2", "--rehash").stdout
    run("apply")
    assert not extra.exists() and x.exists() and y.exists() and z.exists()
    write(x, ["one"])
    run("baseline", "accept", a, b)
    mtime = x.stat().st_mtime_ns
    size = x.stat().st_size
    write(x, ["ten"])
    os.utime(x, ns=(mtime, mtime))
    assert x.stat().st_size == size
    assert rows("--cross-only") == []
    assert b"MODIFIED" in run("verify", a, b).stdout
    x.rename(a / "renamed")
    assert b"NEW" in run("verify", a, b, "--extensionless").stdout
    assert b"MISSING" in run("verify", a, b).stdout
    write(x, ["one"])
    y.unlink()
    shutil.copyfile(x, y)
    z.unlink()
    run(*change, "--dry-run")
    y.unlink()
    run("apply", fail=True)
    assert x.exists()
    shutil.copyfile(x, y)
    q = root / "q"
    q.mkdir()
    (q / x.name).write_bytes(b"keep")
    run(a, b, "--modify-from", a, "--action", "quarantine", "--quarantine-dir", q, "--auto", fail=True)
    assert x.exists() and (q / x.name).read_bytes() == b"keep"
    if os.name == "posix":
        import fcntl

        with open(str(db) + ".lock", "r+") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            run("db", "stats", fail=True)
        peer = a / "peer.zip"
        shutil.copyfile(x, peer)
        x.chmod(0o600)
        peer.chmod(0o644)
        run(a, b, "--modify-from", a, "--action", "hardlink", "--auto", fail=True)
        assert x.read_bytes() == peer.read_bytes() and not x.samefile(peer)
        peer.unlink()
        x.chmod(0o644)
        outside = root / "private"
        outside.mkdir()
        shutil.copyfile(x, outside / x.name)
        (a / "skip").symlink_to(outside)
        assert len(rows()) == 1
        run(a / "skip", b, fail=True)
        if os.getuid() != 0:
            shutil.copyfile(x, peer)
            a.chmod(0o555)
            try:
                for action in ("hardlink", "delete"):
                    run(a, b, "--action", action, "--auto", "--modify-from", a, fail=True)
                    assert x.exists() and not x.samefile(peer) and not x.samefile(y)
            finally:
                a.chmod(0o755)
                peer.unlink()
        raw = a / os.fsdecode(b"raw-\xff.zip")
        x.rename(raw)
        run(*change, "--auto")
        assert not raw.exists() and y.exists() and (outside / x.name).exists()


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    a, b, db = root / "A", root / "B", root / "index.db"
    a.mkdir()
    b.mkdir()
    x, y = a / "x.zip", a / "y.zip"
    write(y, ["safe"])
    shutil.copyfile(y, x)
    preview = [a, b, "--action", "hardlink", "--modify-from", a, "--dry-run"]
    env = dict(os.environ, XDG_DATA_HOME=str(root), LOCALAPPDATA=str(root))
    subprocess.run([exe, *preview, "--no-db"], check=True, env=env)
    assert not (root / "zipdupes").exists()
    assert subprocess.run([exe, "apply", "--no-db"], capture_output=True, env=env).returncode != 0
    assert not x.samefile(y)
    run(*preview)
    run("apply")
    assert x.samefile(y)
    with sqlite3.connect(db) as c:
        assert c.execute("select count(*) from paths").fetchone()[0] == 2
        assert c.execute("pragma foreign_key_check").fetchall() == []
    c.close()

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    a, b, db = root / "A", root / "B", root / "index.db"
    a.mkdir()
    b.mkdir()
    x, y = a / "a.zip", b / "b.zip"
    write(x, ["one"])
    write(y, ["two"])
    run("baseline", "accept", a, b)
    x.write_bytes(b"invalid")
    y.unlink()
    result = run("verify", a, b).stdout
    assert b"MISSING" in result and b"CORRUPTED" in result

    with zipfile.ZipFile(x, "w", compression=8) as z:
        z.writestr("x", "normal")
    data = bytearray(x.read_bytes())
    data[32] ^= 8
    x.write_bytes(data)
    assert b"CORRUPTED" in run("verify", a, "--deep").stdout

    if sys.platform.startswith("linux"):
        import signal
        import time

        write(x, ["one"])
        shutil.copyfile(x, y)
        run("scan", a, b, "--hash-all")
        tmp_link = a / ".zipdupes-interrupted"

        def interrupted_link():
            os.link(y, tmp_link)
            with sqlite3.connect(db) as c:
                ids = dict(c.execute("select path,file_id from paths"))
                job = c.execute("insert into operations(action,target,original,state) values('Hardlink',?,?,'pending')",
                                (bytes(x), ids[bytes(x)])).lastrowid
                c.execute("insert into destinations values(?,?,?)", (job, bytes(y), ids[bytes(y)]))
                c.execute("insert into pending_links values(?,?)", (job, bytes(tmp_link)))
            c.close()

        interrupted_link()
        run("db", "stats")
        assert not tmp_link.exists() and not x.samefile(y)
        interrupted_link()
        y.unlink()
        run("db", "stats")
        assert tmp_link.exists() and tmp_link.stat().st_nlink == 1
        tmp_link.rename(y)
        interrupted_link()
        os.replace(tmp_link, x)
        run("db", "stats")
        with sqlite3.connect(db) as c:
            assert c.execute("select count(distinct file_id),count(*) from paths").fetchone() == (1, 2)
            assert c.execute("select count(*) from path_roots").fetchone()[0] == 2
        c.close()
        x.unlink()
        y.unlink()
        with zipfile.ZipFile(x, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("large", bytes(64 * 1024 * 1024))
        run("baseline", "accept", a)
        proc = subprocess.Popen([exe, "verify", a, "--deep", "--lang", "en", "--db", db], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        limit = time.monotonic() + 10
        expanding = False
        while proc.poll() is None and time.monotonic() < limit:
            handles = Path(f"/proc/{proc.pid}/fd")
            if sum(f.resolve() == x for f in handles.glob("*")) >= 2:
                expanding = True
                proc.send_signal(signal.SIGINT)
                break
        out, err = proc.communicate(timeout=10)
        assert expanding and proc.returncode == 130 and b"CORRUPTED" not in out, (out, err)
        assert b"UNCHANGED" in run("verify", a, "--deep").stdout
        assert not run("scan", a).stderr

    if sys.platform == "win32":
        nested = a / ("long-" * 30) / ("directory-" * 15)
        nested.mkdir(parents=True)
        write(nested / "日本語.zip", ["kept"])
        source = root / "outside"
        source.mkdir()
        write(source / "via.zip", ["kept"])
        junction = b / "junction"
        subprocess.run(["cmd.exe", "/c", "mklink", "/J", junction, source], check=True)
        try:
            assert b"via.zip" not in run(a, b, "--format", "json").stdout
            run(junction, fail=True)
            run("baseline", "accept", a)
            assert "日本語.zip" in run("verify", a).stdout.decode()
        finally:
            junction.rmdir()

if sys.platform == "linux":
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        db = root / "index.db"
        files = [root / name for name in ("a.zip", "b.zip", "c.zip")]
        write(files[0], ["same"])
        for path in files[1:]:
            shutil.copyfile(files[0], path)
        for path in files:
            path.chmod(0o600)
        files[2].chmod(0o644)
        before = [p.stat().st_ino for p in files]
        result = run(root, "--modify-from", root, "--action", "hardlink", "--auto", "--keep", "first", fail=True)
        assert [p.stat().st_ino for p in files] == before
        assert b"c.zip" in result.stderr and b"permissions differ" in result.stderr

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    db = root / "index.db"
    a, b = root / "A", root / "B"
    a.mkdir()
    b.mkdir()
    write(a / "1.zip", ["same"])
    shutil.copyfile(a / "1.zip", a / "2.zip")
    os.link(a / "2.zip", b / "1.zip")
    shutil.copyfile(b / "1.zip", b / "2.zip")
    run(root, "--modify-from", root, "--action", "hardlink", "--keep", "first", "--auto")
    assert (a / "1.zip").samefile(a / "2.zip")
    assert (b / "1.zip").samefile(b / "2.zip")
    assert not (a / "1.zip").samefile(b / "1.zip")

print("verify OK")
