#!/usr/bin/env python3
"""Copy a regular ZIP into a private directory, verify its digest, and unpack safely."""
import hashlib
import json
import os
import shutil
import stat
import sys
import zipfile
from pathlib import Path, PurePosixPath

source, manifest, staging = sys.argv[1:]
with open(manifest, encoding="utf-8") as stream:
    spec = json.load(stream)
expected = spec["sha256"].lower()
if len(expected) != 64 or any(c not in "0123456789abcdef" for c in expected):
    raise ValueError("Invalid pinned Chrome SHA256")
fd = os.open(source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
with os.fdopen(fd, "rb") as stream:
    if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
        raise ValueError("Chrome archive must be a regular file")
    with open(Path(staging) / "chrome.zip", "xb") as target:
        shutil.copyfileobj(stream, target)
archive = Path(staging) / "chrome.zip"
with archive.open("rb") as stream:
    digest = hashlib.file_digest(stream, "sha256").hexdigest()
if digest != expected:
    raise ValueError("Chrome archive SHA256 does not match the pinned version")
out = Path(staging) / "contents"
out.mkdir(mode=0o700)
seen = set()
with zipfile.ZipFile(archive) as package:
    for entry in package.infolist():
        name = entry.filename
        path = PurePosixPath(name)
        if (not name or name.startswith("/") or "\\" in name or
                any(p in (".", "..") for p in name.rstrip("/").split("/")) or
                not path.parts or path.parts[0] != "chrome-linux64"):
            raise ValueError(f"Invalid archive path: {name!r}")
        normalized = str(path)
        if normalized in seen:
            raise ValueError(f"Duplicate archive path: {name!r}")
        seen.add(normalized)
        mode = entry.external_attr >> 16
        kind = stat.S_IFMT(mode)
        if kind not in (0, stat.S_IFREG, stat.S_IFDIR):
            raise ValueError(f"Non-regular archive entry: {name!r}")
        destination = out.joinpath(*path.parts)
        if entry.is_dir():
            if kind == stat.S_IFREG:
                raise ValueError("Invalid directory entry")
            destination.mkdir(parents=True, exist_ok=True, mode=0o755)
        else:
            if kind == stat.S_IFDIR:
                raise ValueError("Invalid file entry")
            destination.parent.mkdir(parents=True, exist_ok=True, mode=0o755)
            with package.open(entry) as src, destination.open("xb") as dst:
                shutil.copyfileobj(src, dst)
            destination.chmod(0o755 if mode & 0o111 else 0o644)
chrome = out / "chrome-linux64" / "chrome"
if not chrome.is_file() or not os.access(chrome, os.X_OK):
    raise ValueError("Chrome executable missing from archive")
print(spec["version"])
