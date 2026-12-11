"""Acceptance tests for scripts/release-tag.py and the release workflow's permissions."""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'scripts' / 'release-tag.py'
WORKFLOW = ROOT / '.github' / 'workflows' / 'release.yml'
CI = ROOT / '.github' / 'workflows' / 'ci.yml'


def git_env(committer: str, author: str | None = None) -> dict[str, str]:
    return {
        **os.environ,
        'GIT_AUTHOR_DATE': author or committer,
        'GIT_COMMITTER_DATE': committer,
        'GIT_AUTHOR_NAME': 't',
        'GIT_AUTHOR_EMAIL': 't@example.invalid',
        'GIT_COMMITTER_NAME': 't',
        'GIT_COMMITTER_EMAIL': 't@example.invalid',
        'GIT_CONFIG_GLOBAL': os.devnull,
        'GIT_CONFIG_SYSTEM': os.devnull,
    }


def git(repo: Path, *args: str) -> None:
    subprocess.run(['git', *args], cwd=repo, env=git_env('2026-01-01T00:00:00Z'), check=True, capture_output=True)


def commit(repo: Path, committer: str, author: str | None = None) -> None:
    subprocess.run(
        ['git', 'commit', '--allow-empty', '-q', '-m', 'c'],
        cwd=repo,
        env=git_env(committer, author),
        check=True,
        capture_output=True,
    )


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    r = tmp_path / 'repo'
    r.mkdir()
    git(r, 'init', '-q')
    return r


def run(cwd: Path, *args: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        check=False,
        cwd=cwd,
        capture_output=True,
        text=True,
        env=env or os.environ,
    )


def out(cwd: Path, *args: str) -> str:
    r = run(cwd, *args)
    assert r.returncode == 0, r.stderr
    return r.stdout.strip()


def test_untagged_commit_gets_new_tag(repo: Path) -> None:
    commit(repo, '2026-12-09T23:30:00Z')
    assert out(repo) == 'new v2026.12.9'


def test_committer_date_in_utc_without_padding(repo: Path) -> None:
    commit(repo, '2026-01-05T00:10:00+02:00', author='2026-03-20T12:00:00Z')
    assert out(repo) == 'new v2026.1.4'


def test_taken_day_tag_gets_suffix(repo: Path) -> None:
    commit(repo, '2026-12-09T01:00:00Z')
    git(repo, 'tag', 'v2026.12.9')
    commit(repo, '2026-12-09T05:00:00Z')
    assert out(repo) == 'new v2026.12.9.2'
    git(repo, 'tag', 'v2026.12.9.2', 'HEAD~1')
    assert out(repo) == 'new v2026.12.9.3'


def test_head_already_tagged_is_existing(repo: Path) -> None:
    commit(repo, '2026-12-09T01:00:00Z')
    git(repo, 'tag', 'v2026.12.9.2')
    assert out(repo) == 'existing v2026.12.9.2'


def test_highest_tag_wins_numerically(repo: Path) -> None:
    commit(repo, '2026-12-09T01:00:00Z')
    git(repo, 'tag', 'v2026.12.9')
    git(repo, 'tag', 'v2026.12.9.2')
    assert out(repo) == 'existing v2026.12.9.2'
    git(repo, 'tag', 'v2026.12.10')
    assert out(repo) == 'existing v2026.12.10'


def test_non_calver_tags_ignored(repo: Path) -> None:
    commit(repo, '2026-12-09T01:00:00Z')
    git(repo, 'tag', 'v0.1.0')
    git(repo, 'tag', 'latest')
    assert out(repo) == 'new v2026.12.9'


def test_not_a_git_repo(tmp_path: Path) -> None:
    plain = tmp_path / 'plain'
    plain.mkdir()
    env = {**os.environ, 'GIT_CEILING_DIRECTORIES': str(tmp_path)}
    r = run(plain, env=env)
    assert r.returncode != 0
    assert r.stdout == ''
    assert 'Traceback' not in r.stderr
    assert len(r.stderr.strip().splitlines()) == 1
    assert 'git' in r.stderr.lower()


def test_unresolvable_rev(repo: Path) -> None:
    commit(repo, '2026-12-09T01:00:00Z')
    r = run(repo, '--rev', 'nosuchref')
    assert r.returncode != 0
    assert r.stdout == ''
    assert 'Traceback' not in r.stderr
    assert len(r.stderr.strip().splitlines()) == 1
    assert 'nosuchref' in r.stderr


def test_workflow_runs_on_main_and_releases_only_on_push() -> None:
    text = WORKFLOW.read_text()
    doc = yaml.safe_load(text)
    triggers = doc.get('on', doc.get(True))
    assert triggers == {'push': {'branches': ['main']}, 'pull_request': {'branches': ['main']}}
    assert doc['jobs']['release']['if'] == "github.event_name == 'push'"
    assert 'if' not in doc['jobs']['build']
    assert 'DRY_RUN' not in text


def test_ci_has_no_nix_build_job() -> None:
    doc = yaml.safe_load(CI.read_text())
    assert set(doc['jobs']) == {'rust-lint', 'rust-test', 'harness'}


def test_contents_write_only_under_release_job() -> None:
    text = WORKFLOW.read_text()
    assert text.count('contents: write') == 1
    assert re.search(r'^  release:\n(?:(?!^  \S).*\n)*?\s+contents: write', text, re.MULTILINE)
