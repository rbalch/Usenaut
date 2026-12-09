#!/usr/bin/env python3
"""Decide the CalVer release tag for a commit.

Reads the git repo in the current directory and prints exactly one line:

* ``existing vX`` when REV already carries a CalVer tag (the highest, compared as a
  numeric tuple, when there are several).
* ``new vX`` otherwise, where ``X`` is REV's committer date in UTC as ``YYYY.M.D``
  (no zero-padding). When ``vYYYY.M.D`` belongs to another commit, ``X`` gets the first
  free ``.N`` suffix with N >= 2.

Tags that do not match the CalVer pattern are ignored. Usage::

    python3 scripts/release-tag.py [--rev REV]

Standard library plus ``git`` only, and it must stay runnable on Python 3.12.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from datetime import UTC, datetime

CALVER = re.compile(r'^v(\d{4})\.(\d{1,2})\.(\d{1,2})(?:\.(\d+))?$')


class ReleaseTagError(Exception):
    """A failure to report as one stderr line, without a traceback."""


def git(*args: str) -> str:
    try:
        done = subprocess.run(['git', *args], capture_output=True, text=True, check=False)
    except OSError as err:
        raise ReleaseTagError(f'cannot run git: {err}') from err
    if done.returncode != 0:
        lines = done.stderr.strip().splitlines()
        raise ReleaseTagError(lines[-1] if lines else f'git {args[0]} failed')
    return done.stdout.strip()


def parse(tag: str) -> tuple[int, ...] | None:
    """The tag's numeric parts, or None when it is not a CalVer tag."""
    m = CALVER.match(tag)
    if m is None:
        return None
    return tuple(int(g) for g in m.groups() if g is not None)


def calver_tags(raw: str) -> dict[str, tuple[int, ...]]:
    parsed = {tag: parse(tag) for tag in raw.splitlines()}
    return {tag: nums for tag, nums in parsed.items() if nums is not None}


def decide(rev: str) -> str:
    try:
        commit = git('rev-parse', '--verify', '--quiet', f'{rev}^{{commit}}')
    except ReleaseTagError as err:
        raise ReleaseTagError(f'cannot resolve revision {rev!r}: {err}') from err
    held = calver_tags(git('tag', '--points-at', commit))
    if held:
        return f'existing {max(held, key=held.__getitem__)}'
    stamp = datetime.fromtimestamp(int(git('log', '-1', '--format=%ct', commit)), tz=UTC)
    base = f'v{stamp.year}.{stamp.month}.{stamp.day}'
    taken = set(calver_tags(git('tag', '--list')))
    if base not in taken:
        return f'new {base}'
    n = 2
    while f'{base}.{n}' in taken:
        n += 1
    return f'new {base}.{n}'


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0] if __doc__ else None)
    parser.add_argument('--rev', default='HEAD', help='commit to tag (default: HEAD)')
    args = parser.parse_args()
    try:
        print(decide(args.rev))
    except ReleaseTagError as err:
        print(f'release-tag: {err}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
