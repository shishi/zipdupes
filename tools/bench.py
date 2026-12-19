#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import shutil
import sys
import tempfile
import time
import zipfile
from pathlib import Path

PATTERNS = (
    "no_duplicates",
    "exact_duplicates",
    "same_content_different_name",
    "containment",
    "frequent_entry",
    "partial_duplicates",
)
RUNS = ("initial", "incremental")


def _blob(seed, size):
    data = bytearray()
    counter = 0
    while len(data) < size:
        data.extend(hashlib.sha256(f"{seed}#{counter}".encode()).digest())
        counter += 1
    return bytes(data[:size])


def _entries(pattern, index, count):
    if pattern == "no_duplicates":
        return [(f"entry{j}.txt", _blob(f"no_duplicates:{index}:{j}", 512)) for j in range(3)]
    if pattern == "exact_duplicates":
        template = index % max(1, count // 10)
        return [(f"entry{j}.txt", _blob(f"exact_duplicates:{template}:{j}", 512)) for j in range(3)]
    if pattern == "same_content_different_name":
        template = index % max(1, count // 10)
        return [
            (f"entry-{index}-{j}.txt", _blob(f"same_content_different_name:{template}:{j}", 512))
            for j in range(3)
        ]
    if pattern == "containment":
        pair = index // 2
        entries = [(f"entry{j}.txt", _blob(f"containment:{pair}:{j}", 512)) for j in range(2)]
        if index % 2:
            entries.append(("entry2.txt", _blob(f"containment:{pair}:extra", 512)))
        return entries
    if pattern == "frequent_entry":
        return [
            ("common.txt", _blob("frequent_entry:common", 1024)),
            ("entry0.txt", _blob(f"frequent_entry:{index}:0", 512)),
            ("entry1.txt", _blob(f"frequent_entry:{index}:1", 512)),
        ]
    if pattern == "partial_duplicates":
        group = index // 10
        entries = [(f"entry{j}.txt", _blob(f"partial_duplicates:{group}:{j}", 1024)) for j in range(3)]
        entries.append(("unique.txt", _blob(f"partial_duplicates:{index}:unique", 512)))
        return entries
    raise ValueError(pattern)


def _write_zip(path, entries):
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, data in entries:
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = 0o644 << 16
            archive.writestr(info, data)


def _generate(pattern, count, directory):
    width = max(6, len(str(count)))
    for index in range(count):
        _write_zip(directory / f"{index:0{width}d}.zip", _entries(pattern, index, count))


def _parse_stats(text):
    for line in text.splitlines():
        if line.startswith("STATS "):
            return json.loads(line.removeprefix("STATS "))
    return None


def _run(binary, arguments):
    start = time.perf_counter()
    read_fd, write_fd = os.pipe()
    pid = os.fork()
    if pid == 0:
        try:
            os.close(read_fd)
            devnull_fd = os.open(os.devnull, os.O_RDWR)
            os.dup2(devnull_fd, 0)
            os.dup2(devnull_fd, 1)
            os.dup2(write_fd, 2)
            for fd in (write_fd, devnull_fd):
                if fd > 2:
                    os.close(fd)
            os.execvpe(binary, [binary, *arguments], os.environ)
        except BaseException:
            os._exit(127)
    os.close(write_fd)
    chunks = []
    while True:
        chunk = os.read(read_fd, 65536)
        if not chunk:
            break
        chunks.append(chunk)
    os.close(read_fd)
    _pid, status, rusage = os.wait4(pid, 0)
    elapsed = time.perf_counter() - start
    if os.WIFEXITED(status):
        exit_code = os.WEXITSTATUS(status)
    elif os.WIFSIGNALED(status):
        exit_code = -os.WTERMSIG(status)
    else:
        exit_code = 1
    return exit_code, elapsed, int(rusage.ru_maxrss), b"".join(chunks).decode("utf-8", "replace")


def main(argv=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("binary")
    parser.add_argument("--count", type=int, default=10000)
    parser.add_argument("--output", "-o", default=None)
    parser.add_argument("--workdir", default=None)
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args(argv)
    if args.count < 0:
        parser.error("--count must be non-negative")
    if shutil.which(args.binary) is None:
        print(f"binary not executable: {args.binary}", file=sys.stderr)
        return 2
    output = None
    try:
        if args.output:
            output = open(args.output, "w", encoding="utf-8")
        out = output if output is not None else sys.stdout

        def emit(record):
            out.write(json.dumps(record, ensure_ascii=False, separators=(",", ":")) + "\n")
            out.flush()

        if args.workdir:
            Path(args.workdir).mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="zipdupes-bench-", dir=args.workdir) as base_name:
            base = Path(base_name)
            for pattern in PATTERNS:
                directory = base / pattern
                directory.mkdir()
                db = base / f"{pattern}.db"
                _generate(pattern, args.count, directory)
                failure = None
                for run in (("full",) if args.full else RUNS):
                    arguments = ["find", str(directory), "--db", str(db), "--stats", "--format", "jsonl"]
                    if args.full:
                        arguments.extend(["--verification", "full"])
                    exit_code, elapsed, peak_rss_kb, stderr = _run(args.binary, arguments)
                    stats = _parse_stats(stderr)
                    emit(
                        {
                            "pattern": pattern,
                            "run": run,
                            "count": args.count,
                            "elapsed_seconds": round(elapsed, 6),
                            "peak_rss_kb": peak_rss_kb,
                            "db_size_bytes": db.stat().st_size if db.exists() else 0,
                            "exit_code": exit_code,
                            "stats": stats,
                        }
                    )
                    if exit_code != 0:
                        failure = f"zipdupes failed: pattern={pattern} run={run} exit_code={exit_code}"
                        break
                    if stats is None:
                        failure = f"missing STATS: pattern={pattern} run={run}"
                        break
                if failure is not None:
                    print(failure, file=sys.stderr)
                    return 1
                shutil.rmtree(directory)
                db.unlink()
        return 0
    except OSError as error:
        print(str(error), file=sys.stderr)
        return 1
    finally:
        if output is not None:
            output.close()


if __name__ == "__main__":
    sys.exit(main())
