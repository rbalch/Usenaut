"""Acceptance tests for scripts/red_proof.py (the `make red-proof` target)."""

from __future__ import annotations

import importlib.util
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'scripts' / 'red_proof.py'
spec = importlib.util.spec_from_file_location('red_proof', SCRIPT)
assert spec is not None and spec.loader is not None
rp = importlib.util.module_from_spec(spec)
sys.modules['red_proof'] = rp  # dataclasses need the module registered
spec.loader.exec_module(rp)

STREAM = """\
   Compiling usenaut-core v0.1.0 (/w/crates/usenaut-core)
warning: unused variable: `x`
 --> crates/usenaut-core/src/lib.rs:3:9
  |
3 |     let x = 1;
  |         ^ help: if this is intentional, prefix it with an underscore: `_x`

    Finished `test` profile [unoptimized + debuginfo] target(s) in 1.20s
     Running unittests src/lib.rs (target/debug/deps/usenaut_core-0123456789abcdef)
tests::shared: test
tests::only_core: test

2 tests, 0 benchmarks
     Running tests/release_parse.rs (target/debug/deps/release_parse-fedcba9876543210)
shared: test
bench_thing: benchmark

1 test, 1 benchmark
   Doc-tests usenaut_core
doc_one: test

1 test, 0 benchmarks
"""


def vcs(cwd: Path, *args: str) -> str:
    env = {**os.environ, 'GIT_AUTHOR_NAME': 't', 'GIT_AUTHOR_EMAIL': 't@t', 'GIT_COMMITTER_NAME': 't'}
    env['GIT_COMMITTER_EMAIL'] = 't@t'
    return subprocess.run(['git', *args], cwd=cwd, check=True, capture_output=True, text=True, env=env).stdout


def make_repo(tmp_path: Path) -> Path:
    repo = tmp_path / 'repo'
    repo.mkdir()
    vcs(repo, 'init', '-q')
    (repo / 'a.txt').write_text('1')
    vcs(repo, 'add', '.')
    vcs(repo, 'commit', '-qm', 'one')
    (repo / 'a.txt').write_text('2')
    vcs(repo, 'commit', '-qam', 'two')
    return repo


# --- parsing and difference ---------------------------------------------------


def test_parse_list_keys_by_target_without_hash_and_ignores_noise() -> None:
    parsed = rp.parse_list(STREAM)
    assert set(parsed) == {
        ('usenaut_core', 'tests::shared'),
        ('usenaut_core', 'tests::only_core'),
        ('release_parse', 'shared'),
    }
    assert parsed[('release_parse', 'shared')].endswith('release_parse-fedcba9876543210')


def test_new_tests_keeps_same_name_in_two_targets_apart() -> None:
    at_commit = {('a', 'same'): '/b/a-1', ('b', 'same'): '/b/b-1', ('b', 'other'): '/b/b-1'}
    at_parent = {('a', 'same'): '/b/a-0'}
    assert rp.new_tests(at_commit, at_parent) == [('b', 'other'), ('b', 'same')]


# --- summaries and exit codes -------------------------------------------------


def test_render_all_fail() -> None:
    lines, code = rp.render(rp.Outcome('abc1234', new=[('t', 'a'), ('t', 'b')]))
    assert lines == ['red-proof: 2 new tests at abc1234, all fail']
    assert code == 0


def test_render_some_pass() -> None:
    out = rp.Outcome('abc1234', new=[('t', 'a'), ('t', 'b')], passing=[('t', 'b')])
    lines, code = rp.render(out)
    assert lines == ['red-proof: passes at red: t b', 'red-proof: 1 of 2 new tests already pass at abc1234']
    assert code == 1


def test_render_no_new_tests() -> None:
    assert rp.render(rp.Outcome('abc1234')) == (['red-proof: no new Rust tests at abc1234'], 0)


def test_render_does_not_compile() -> None:
    lines, code = rp.render(rp.Outcome('abc1234', compiled=False))
    assert lines == [
        (
            'red-proof: tests do not compile at abc1234; red by compile error, '
            'no single test checked (commit signature stubs to check each)'
        )
    ]
    assert code == 0


JSON_STREAM = (
    '{"reason":"compiler-artifact","package_id":"a","manifest_path":"/w/crates/core/Cargo.toml",'
    '"profile":{"test":true},"executable":"/t/debug/deps/core_unit-abc123"}\n'
    '{"reason":"compiler-artifact","manifest_path":"/w/Cargo.toml","profile":{"test":false},"executable":null}\n'
    'not json\n'
    '{"reason":"compiler-artifact","manifest_path":"/w/Cargo.toml","profile":{"test":true},'
    '"executable":"/t/debug/deps/release_parse-def456"}\n'
)


def test_package_dirs_maps_each_test_executable_to_its_package() -> None:
    assert rp.package_dirs(JSON_STREAM) == {
        '/t/debug/deps/core_unit-abc123': Path('/w/crates/core'),
        '/t/debug/deps/release_parse-def456': Path('/w'),
    }


def test_each_test_runs_in_its_package_dir_with_an_absolute_binary(tmp_path: Path) -> None:
    repo = make_repo(tmp_path)
    calls: list[tuple[str, Path]] = []
    pkg = Path('/pkg/dir')

    def lister(worktree: Path, target_dir: Path) -> dict[tuple[str, str], str]:
        if (worktree / 'a.txt').read_text() == '1':
            return {}
        return {('t', 'x'): 'build/bin-1', ('t', 'y'): 'build/other-1'}

    def locator(worktree: Path, target_dir: Path) -> dict[str, Path]:
        return {str((worktree / 'build/bin-1').resolve()): pkg}

    def runner(binary: str, name: str, cwd: Path) -> bool | None:
        calls.append((name, cwd))
        return None if name == 'y' else False

    out = rp.red_proof('HEAD', repo, lister=lister, runner=runner, locator=locator)
    assert dict(calls)['x'] == pkg
    assert dict(calls)['y'].name.startswith('red-proof-')  # no package known: the worktree root
    assert out.ignored == [('t', 'y')] and out.passing == []


def test_render_reports_ignored_tests_as_neither_pass_nor_fail() -> None:
    lines, code = rp.render(rp.Outcome('abc1234', new=[('t', 'a'), ('t', 'b')], ignored=[('t', 'b')]))
    assert lines == [
        'red-proof: ignored, not run (neither pass nor fail): t b',
        'red-proof: 2 new tests at abc1234, none pass',
    ]
    assert code == 0


# --- orchestration --------------------------------------------------------------


def test_worktrees_removed_when_the_build_fails_partway(tmp_path: Path) -> None:
    repo = make_repo(tmp_path)
    seen: list[Path] = []

    def failing(worktree: Path, target_dir: Path) -> None:
        seen.append(worktree)
        assert worktree.exists()
        raise RuntimeError('build failed')

    with pytest.raises(RuntimeError):
        rp.red_proof('HEAD', repo, lister=failing)
    assert seen
    listed = vcs(repo, 'worktree', 'list', '--porcelain')
    assert '/build/' not in listed
    assert not any(p.exists() for p in seen)


def test_red_proof_reports_passing_new_tests(tmp_path: Path) -> None:
    repo = make_repo(tmp_path)

    def lister(worktree: Path, target_dir: Path) -> dict[tuple[str, str], str]:
        base = {('t', 'old'): 'bin'}
        if (worktree / 'a.txt').read_text() == '2':
            return {**base, ('t', 'good'): 'bin', ('t', 'bad'): 'bin'}
        return base

    out = rp.red_proof('HEAD', repo, lister=lister, runner=lambda b, n, w: n == 'bad')
    assert out.new == [('t', 'bad'), ('t', 'good')]
    assert out.passing == [('t', 'bad')]


def test_unparsable_parent_is_a_setup_error(tmp_path: Path) -> None:
    repo = make_repo(tmp_path)
    with pytest.raises(rp.RedProofError):
        rp.red_proof('HEAD', repo, lister=lambda w, t: None if (w / 'a.txt').read_text() == '1' else {})


# --- Makefile and CI ------------------------------------------------------------


def test_makefile_phony_lists_red_proof_and_ci_never_runs_it() -> None:
    first = (ROOT / 'Makefile').read_text().splitlines()[0]
    assert first.startswith('.PHONY:') and 'red-proof' in first.split()
    for wf in (ROOT / '.github' / 'workflows').iterdir():
        assert 'red-proof' not in wf.read_text(), wf


def make_stderr(r: subprocess.CompletedProcess[str]) -> list[str]:
    """The script's stderr lines: make adds its own `make[N]: *** ... Error 2` trailer when a recipe fails."""
    return [line for line in r.stderr.strip().splitlines() if not re.match(r'make[:\[]', line)]


def make(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(['make', '-s', *args], cwd=ROOT, check=False, capture_output=True, text=True)


def test_make_red_proof_without_sha() -> None:
    r = make('red-proof')
    assert r.returncode == 2
    assert make_stderr(r) == ['red-proof: set SHA=<test commit>']


def test_make_red_proof_unknown_commit() -> None:
    r = make('red-proof', 'SHA=nosuchcommit')
    assert r.returncode == 2
    lines = make_stderr(r)
    assert len(lines) == 1 and 'nosuchcommit' in lines[0]


# --- real cargo on a tiny offline workspace ---------------------------------------


def tiny_repo(tmp_path: Path, parent: dict[str, str], commit: dict[str, str]) -> Path:
    """A dependency-free crate `tiny` in its own repo: a parent commit, then a commit changing the given files."""
    repo = tmp_path / 'tiny'
    repo.mkdir()
    vcs(repo, 'init', '-q')
    # `[workspace]` stops cargo walking up from the worktree under build/ to this repo's own Cargo.toml.
    (repo / 'Cargo.toml').write_text('[workspace]\n\n[package]\nname = "tiny"\nversion = "0.1.0"\nedition = "2021"\n')
    (repo / '.gitignore').write_text('/target\n/build\n')
    for files in (parent, commit):
        for rel, body in files.items():
            (repo / rel).parent.mkdir(parents=True, exist_ok=True)
            (repo / rel).write_text(body)
        vcs(repo, 'add', '-A')
        vcs(repo, 'commit', '-qm', 'step')
    return repo


def real_run(repo: Path) -> rp.Outcome:
    return rp.red_proof('HEAD', repo, locator=rp.locate_packages)


def test_real_tests_appended_to_an_existing_test_file_are_seen(tmp_path: Path) -> None:
    old = '#[test]\nfn old() {}\n'
    repo = tiny_repo(
        tmp_path,
        {'src/lib.rs': '', 'tests/t.rs': old},
        {'tests/t.rs': old + '#[test]\nfn new_fails() {\n    assert!(false);\n}\n'},
    )
    out = real_run(repo)
    assert out.new == [('t', 'new_fails')] and out.passing == []


def test_real_unit_tests_added_in_src_lib_are_seen(tmp_path: Path) -> None:
    unit = '#[cfg(test)]\nmod tests {\n    #[test]\n    fn unit() {\n        assert!(false);\n    }\n}\n'
    repo = tiny_repo(tmp_path, {'src/lib.rs': ''}, {'src/lib.rs': unit})
    out = real_run(repo)
    assert out.new == [('tiny', 'tests::unit')] and out.passing == []


def test_real_stub_plus_new_test_that_passes_is_listed_not_a_compile_error(tmp_path: Path) -> None:
    repo = tiny_repo(
        tmp_path,
        {'src/lib.rs': ''},
        {
            'src/lib.rs': 'pub fn f() -> i32 {\n    0\n}\n',
            'tests/fresh.rs': '#[test]\nfn ok() {\n    assert_eq!(tiny::f(), 0);\n}\n',
        },
    )
    out = real_run(repo)
    assert out.compiled and out.passing == [('fresh', 'ok')]


def test_real_a_test_that_does_not_compile_is_a_compile_red(tmp_path: Path) -> None:
    repo = tiny_repo(
        tmp_path,
        {'src/lib.rs': ''},
        {'tests/bad.rs': '#[test]\nfn t() {\n    tiny::missing();\n}\n'},
    )
    assert not real_run(repo).compiled


def test_real_a_failure_that_is_not_a_compile_error_is_a_setup_error(tmp_path: Path) -> None:
    repo = tiny_repo(tmp_path, {'src/lib.rs': ''}, {'Cargo.toml': '[workspace]\n[package\n'})
    with pytest.raises(rp.RedProofError, match=r'failed at [0-9a-f]+ without a compile error: error: '):
        real_run(repo)


# --- keys, runner results, setup paths ----------------------------------------------


def test_the_same_target_and_name_in_two_binaries_fails_closed() -> None:
    text = (
        '     Running tests/t.rs (a/t-1111111111)\nsame: test\n'
        '     Running crates/x/tests/t.rs (b/t-2222222222)\nsame: test\n'
    )
    with pytest.raises(rp.RedProofError):
        rp.parse_list(text)


def fake_binary(tmp_path: Path, output: str, code: int) -> str:
    exe = tmp_path / 'fake-bin'
    exe.write_text(f'#!/bin/sh\ncat <<"EOT"\n{output}\nEOT\nexit {code}\n')
    exe.chmod(0o755)
    return str(exe)


@pytest.mark.parametrize(
    ('output', 'code', 'expected'),
    [
        ('test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out', 0, True),
        ('test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out', 101, False),
        ('test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out', 0, None),
    ],
)
def test_run_test_reads_the_result_line(tmp_path: Path, output: str, code: int, expected: bool | None) -> None:
    assert rp.run_test(fake_binary(tmp_path, output, code), 'n', tmp_path) is expected


@pytest.mark.parametrize(
    ('output', 'code'),
    [
        ('test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out', 0),
        ('thread crashed', 139),
        ('', 0),
    ],
)
def test_run_test_that_did_not_run_is_a_setup_error_naming_the_test(tmp_path: Path, output: str, code: int) -> None:
    with pytest.raises(rp.RedProofError, match='my_test'):
        rp.run_test(fake_binary(tmp_path, output, code), 'my_test', tmp_path)


def test_root_commit_and_unknown_commit_are_setup_errors(tmp_path: Path) -> None:
    repo = make_repo(tmp_path)
    root = vcs(repo, 'rev-list', '--max-parents=0', 'HEAD').strip()
    with pytest.raises(rp.RedProofError, match='root commit'):
        rp.red_proof(root, repo, lister=lambda w, t: {})
    with pytest.raises(rp.RedProofError, match='nosuchcommit'):
        rp.red_proof('nosuchcommit', repo, lister=lambda w, t: {})


def test_a_sha_that_starts_with_a_dash_is_an_unknown_commit_not_an_option(tmp_path: Path) -> None:
    repo = make_repo(tmp_path)
    with pytest.raises(rp.RedProofError, match='--version'):
        rp.red_proof('--version', repo, lister=lambda w, t: {})


def test_other_worktrees_records_are_left_alone(tmp_path: Path) -> None:
    repo = make_repo(tmp_path)
    gone = tmp_path / 'gone-wt'
    vcs(repo, 'worktree', 'add', '--detach', '-q', str(gone))
    shutil.rmtree(gone)  # its directory vanished: a repo-wide prune would drop its record
    rp.red_proof('HEAD', repo, lister=lambda w, t: {})
    assert 'gone-wt' in vcs(repo, 'worktree', 'list', '--porcelain')
