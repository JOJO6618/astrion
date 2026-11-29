"""Pin regular DrvFs attachments before starting the existing WSL sandbox."""

import os
import stat
import sys
from pathlib import PurePosixPath


def open_regular(path: str) -> int:
    components = PurePosixPath(path).parts[1:]
    no_follow = os.O_PATH | os.O_NOFOLLOW | os.O_CLOEXEC
    directory = os.open('/', no_follow | os.O_DIRECTORY)
    try:
        for component in components[:-1]:
            child = os.open(component, no_follow | os.O_DIRECTORY, dir_fd=directory)
            os.close(directory)
            directory = child
        fd = os.open(components[-1], no_follow, dir_fd=directory)
    finally:
        os.close(directory)
    metadata = os.fstat(fd)
    if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink != 1:
        os.close(fd)
        raise OSError('Host attachment is no longer a regular file')
    os.set_inheritable(fd, True)
    return fd


operation, count, *arguments = sys.argv[1:]
files = int(count)
mounts: list[str] = []
try:
    for path in arguments[:files]:
        mounts.extend([operation, str(open_regular(path)), path])
except OSError as error:
    sys.exit(f'Host attachment could not be opened: {error}')
mount_end = arguments.index('--chdir', files)
bwrap = ['/usr/bin/bwrap', *arguments[files:mount_end], *mounts, *arguments[mount_end:]]
os.execv(bwrap[0], bwrap)
