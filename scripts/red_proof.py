"""List the Rust tests a commit adds that already pass there (`make red-proof SHA=<test commit>`).

Not part of `make check` and not run in CI: the squash removes the test commit it inspects.
It checks only tests that compile; a commit whose tests do not compile is reported as a red
by compile error with no single test checked (stub the task's Interface so each compiles).
"""

from __future__ import annotations

import json
import os
import re
import signal
import subprocess
import sys
import uuid
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path

Test = tuple[str, str]  # (target, name)
Listing = dict[Test, str]  # test -> path of the binary that holds it


class RedProofError(Exception):
    """A setup failure: unknown commit, root commit, or a first parent that does not compile (exit 2)."""


class ListFailed(RedProofError):
    """`cargo test --list` failed for a reason other than a compile error; red_proof adds which side."""


@dataclass
class Outcome:
    short_sha: str
    compiled: bool = True
    new: list[Test] = field(default_factory=list)
    passing: list[Test] = field(default_factory=list)
    ignored: list[Test] = field(default_factory=list)


RUNNING = re.compile(r'^\s*Running (?:unittests )?\S.*? \((?P<binary>[^()]+)\)\s*$')
DOC_TESTS = re.compile(r'^\s*Doc-tests\b')
TEST_LINE = re.compile(r'^(?P<name>\S.*): test$')
RESULT = re.compile(r'test result: \w+\. (?P<passed>\d+) passed; (?P<failed>\d+) failed; (?P<ignored>\d+) ignored')
HASH_SUFFIX = re.compile(r'-[0-9a-f]{8,}$')


def target_of(binary: str) -> str:
    """The binary's file name without its hash: `.../release_parse-0f3a...` -> `release_parse`."""
    return HASH_SUFFIX.sub('', Path(binary).name)


def parse_list(text: str) -> Listing:
    """Read a merged `cargo test -- --list` stream; compiler output and doc-tests are ignored."""
    found: Listing = {}
    binary: str | None = None
    for line in text.splitlines():
        if (m := RUNNING.match(line)) is not None:
            binary = m['binary']
        elif DOC_TESTS.match(line):
            binary = None
        elif binary is not None and (m := TEST_LINE.match(line)) is not None:
            key = (target_of(binary), m['name'])
            if found.get(key, binary) != binary:
                raise RedProofError(
                    f'red-proof: test {key[0]} {key[1]} exists in two binaries ({found[key]}, {binary}); '
                    'cannot tell them apart (rename one of the test files)'
                )
            found[key] = binary
    return found


def new_tests(at_commit: Listing, at_parent: Listing) -> list[Test]:
    return sorted(set(at_commit) - set(at_parent))


def render(outcome: Outcome) -> tuple[list[str], int]:
    sha = outcome.short_sha
    if not outcome.compiled:
        message = (
            f'red-proof: tests do not compile at {sha}; red by compile error, '
            'no single test checked (commit signature stubs to check each)'
        )
        return [message], 0
    if not outcome.new:
        return [f'red-proof: no new Rust tests at {sha}'], 0
    ignored = [f'red-proof: ignored, not run (neither pass nor fail): {t} {n}' for t, n in outcome.ignored]
    if not outcome.passing:
        if outcome.ignored:
            return [*ignored, f'red-proof: {len(outcome.new)} new tests at {sha}, none pass'], 0
        return [f'red-proof: {len(outcome.new)} new tests at {sha}, all fail'], 0
    lines = [*ignored, *(f'red-proof: passes at red: {target} {name}' for target, name in outcome.passing)]
    lines.append(f'red-proof: {len(outcome.passing)} of {len(outcome.new)} new tests already pass at {sha}')
    return lines, 1


def list_tests(worktree: Path, target_dir: Path) -> Listing | None:
    """Build and list the workspace's tests; None when they do not compile."""
    env = {**os.environ, 'CARGO_TARGET_DIR': str(target_dir)}
    proc = subprocess.run(
        ['cargo', 'test', '--workspace', '--', '--list'],
        cwd=worktree,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        if 'error[E' in proc.stdout or 'could not compile' in proc.stdout:
            return None
        lines = proc.stdout.strip().splitlines()
        error = next((ln for ln in lines if ln.startswith('error:')), lines[-1] if lines else 'no output')
        raise ListFailed(error)
    return parse_list(proc.stdout)


def package_dirs(json_text: str) -> dict[str, Path]:
    """Map each test executable to its package's directory, from `cargo test --no-run --message-format=json`."""
    dirs: dict[str, Path] = {}
    for line in json_text.splitlines():
        if not line.startswith('{'):
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get('reason') == 'compiler-artifact' and msg.get('executable') and msg.get('profile', {}).get('test'):
            dirs[msg['executable']] = Path(msg['manifest_path']).parent
    return dirs


def locate_packages(worktree: Path, target_dir: Path) -> dict[str, Path]:
    """Build (cached after the listing) and return executable -> package directory."""
    env = {**os.environ, 'CARGO_TARGET_DIR': str(target_dir)}
    proc = subprocess.run(
        ['cargo', 'test', '--workspace', '--no-run', '--message-format=json'],
        cwd=worktree,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
        check=False,
    )
    return package_dirs(proc.stdout)


def absolute_binary(binary: str, worktree: Path) -> str:
    return str((worktree / binary).resolve())


def cwd_for(exe: str, worktree: Path, dirs: dict[str, Path]) -> Path:
    """The directory cargo runs a test executable in: its package's, else the worktree root."""
    return dirs.get(exe, worktree)


def run_test(binary: str, name: str, cwd: Path) -> bool | None:
    """Run one test inside its own binary from `cwd`; None when it is ignored (it ran nothing)."""
    proc = subprocess.run(
        [binary, '--exact', name],
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    m = RESULT.search(proc.stdout)
    if m is None or int(m['passed']) + int(m['failed']) + int(m['ignored']) != 1:
        raise RedProofError(f'red-proof: could not tell whether {name} passed (exit {proc.returncode}, it did not run)')
    if int(m['ignored']):
        return None
    return bool(int(m['passed']))


def git(repo: Path, *args: str) -> str:
    proc = subprocess.run(['git', *args], cwd=repo, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RedProofError(proc.stderr.strip().splitlines()[-1] if proc.stderr.strip() else 'git failed')
    return proc.stdout.strip()


def resolve(repo: Path, rev: str, what: str) -> str:
    proc = subprocess.run(
        ['git', 'rev-parse', '--verify', '--quiet', '--end-of-options', f'{rev}^{{commit}}'],
        cwd=repo,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RedProofError(f'red-proof: {what}')
    return proc.stdout.strip()


def red_proof(
    sha: str,
    repo: Path,
    *,
    lister: Callable[[Path, Path], Listing | None] = list_tests,
    runner: Callable[[str, str, Path], bool | None] = run_test,
    locator: Callable[[Path, Path], dict[str, Path]] | None = None,
) -> Outcome:
    full = resolve(repo, sha, f'unknown commit {sha}')
    short = git(repo, 'rev-parse', '--short', full)
    parent = resolve(repo, f'{full}^1', f'{short} is a root commit, it has no first parent')
    build = repo / 'build'
    build.mkdir(exist_ok=True)
    target_dir = build / 'red-proof-target'
    tree = build / f'red-proof-{os.getpid()}-{uuid.uuid4().hex[:8]}'
    # One worktree, parent first, then the commit checked out over it: checkout gives the files the commit
    # changes a fresh mtime, so cargo rebuilds them in the shared target dir. Two worktrees checked out up
    # front would leave the commit's files older than the parent's build output, and cargo would reuse it.
    made = False
    try:
        git(repo, 'worktree', 'add', '--detach', '--quiet', str(tree), parent)
        made = True
        print(f'red-proof: building the first parent of {short} ...', file=sys.stderr, flush=True)
        side = f'the first parent of {short}'
        try:
            before = lister(tree, target_dir)
        except ListFailed as e:
            raise RedProofError(f'red-proof: cargo test --list failed at {side} without a compile error: {e}') from e
        if before is None:
            raise RedProofError(f'red-proof: the first parent of {short} does not compile')
        git(tree, 'checkout', '--detach', '--quiet', full)
        print(f'red-proof: building {short} ...', file=sys.stderr, flush=True)
        try:
            after = lister(tree, target_dir)
        except ListFailed as e:
            raise RedProofError(f'red-proof: cargo test --list failed at {short} without a compile error: {e}') from e
        if after is None:
            return Outcome(short, compiled=False)
        new = new_tests(after, before)
        dirs = locator(tree, target_dir) if locator is not None else {}
        results: dict[Test, bool | None] = {}
        for t in new:
            exe = absolute_binary(after[t], tree)
            results[t] = runner(exe, t[1], cwd_for(exe, tree, dirs))
        passing = [t for t, r in results.items() if r]
        ignored = [t for t, r in results.items() if r is None]
        return Outcome(short, new=new, passing=passing, ignored=ignored)
    finally:
        if made:
            subprocess.run(
                ['git', 'worktree', 'remove', '--force', str(tree)], cwd=repo, capture_output=True, check=False
            )


def main(argv: list[str]) -> int:
    if len(argv) != 1 or not argv[0]:
        print('red-proof: set SHA=<test commit>', file=sys.stderr)
        return 2
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))  # run the cleanup in `finally`
    try:
        outcome = red_proof(argv[0], Path(__file__).resolve().parents[1], locator=locate_packages)
    except RedProofError as e:
        print(str(e), file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print('red-proof: interrupted', file=sys.stderr)
        return 130
    lines, code = render(outcome)
    print('\n'.join(lines))
    return code


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
