"""Check preference validation and the local and cross-branch views."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path

import pytest

import preferences

# --- builders ------------------------------------------------------------------


def preference(root: Path, title: str, date: str = '2026-01-06', text: str = 'Why, and where it came from.') -> str:
    pid = f'P-{date[5:7]}{date[8:10]}-{preferences.slugify(title)}'
    root.mkdir(parents=True, exist_ok=True)
    (root / f'{pid}.md').write_text(
        f'---\nid: {pid}\ntitle: "{title}"\ndate: \'{date}\'\n---\n- **{pid}: {title}** {text}\n'
    )
    return pid


def check(src: Path) -> int:
    return preferences.main(['check', '--src', str(src)])


def test_preferences_pass_and_an_empty_folder_passes(tmp_path: Path) -> None:
    root = tmp_path / 'prefs'
    root.mkdir()
    (root / '.gitkeep').write_text('')
    assert check(root) == 0
    preference(root, 'Small PRs.')
    assert check(root) == 0


def test_a_duplicate_preference_id_fails(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    root = tmp_path / 'prefs'
    pid = preference(root, 'Small PRs.')
    (root / 'copy.md').write_text((root / f'{pid}.md').read_text())
    assert check(root) == 1
    assert f'{pid} defined twice' in capsys.readouterr().err


def test_a_preference_whose_title_is_not_its_lead_fails(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    root = tmp_path / 'prefs'
    p = root / f'{preference(root, "Small PRs.")}.md'
    p.write_text(p.read_text().replace('**P-0106-small-prs: Small PRs.**', '**P-0106-small-prs: Big PRs.**'))
    assert check(root) == 1
    assert 'must equal the body lead' in capsys.readouterr().err


def test_a_numbered_preference_id_fails(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    root = tmp_path / 'prefs'
    root.mkdir()
    (root / 'P-6-small-prs.md').write_text(
        '---\nid: P-6\ntitle: "Small PRs."\ndate: \'2026-01-06\'\n---\n- **P-6: Small PRs.** x\n'
    )
    assert check(root) == 1
    assert 'is not a date + slug id' in capsys.readouterr().err


# --- view ----------------------------------------------------------------------


def test_the_preferences_view_lists_every_preference_in_order(tmp_path: Path) -> None:
    root = tmp_path / 'prefs'
    later = preference(root, 'Later one.', date='2026-01-09')
    earlier = preference(root, 'Earlier one.', date='2026-01-02')
    out = tmp_path / 'build' / 'preferences.md'
    assert preferences.main(['view', '--src', str(root), '--out', str(out)]) == 0
    text = out.read_text()
    assert text.startswith('# Standing preferences\n')
    assert text.index(f'- **{earlier}: ') < text.index(f'- **{later}: ')


# --- view --refs ---------------------------------------------------------------


def git(cwd: Path, *args: str) -> str:
    env = {
        **os.environ,
        'GIT_AUTHOR_NAME': 't',
        'GIT_AUTHOR_EMAIL': 't@example.com',
        'GIT_COMMITTER_NAME': 't',
        'GIT_COMMITTER_EMAIL': 't@example.com',
        'GIT_CONFIG_GLOBAL': os.devnull,
        'GIT_CONFIG_NOSYSTEM': '1',
    }
    return subprocess.run(['git', *args], cwd=cwd, env=env, check=True, capture_output=True, text=True).stdout.strip()


def test_refs_flags_unsettled_preferences_on_other_branches(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    prefs = tmp_path / 'docs' / 'preferences'
    settled = preference(prefs, 'Small PRs.')
    git(tmp_path, 'init', '-q', '-b', 'develop')
    git(tmp_path, 'add', '-A')
    git(tmp_path, 'commit', '-q', '-m', 'base')
    git(tmp_path, 'update-ref', 'refs/remotes/origin/develop', 'HEAD')
    # a feature branch, pushed and fetched, that proposes a preference
    git(tmp_path, 'checkout', '-q', '-b', 'feature')
    pending = preference(prefs, 'Tests first.', date='2026-01-08')
    git(tmp_path, 'add', '-A')
    git(tmp_path, 'commit', '-q', '-m', 'feature')
    git(tmp_path, 'update-ref', 'refs/remotes/origin/feature', 'HEAD')
    git(tmp_path, 'checkout', '-q', 'develop')
    assert not (prefs / f'{pending}.md').exists()
    monkeypatch.chdir(tmp_path)

    assert preferences.main(['view', '--out', 'build/preferences.md', '--refs', 'origin']) == 0
    text = Path('build/preferences.md').read_text()
    head, _, others = text.partition(preferences.NOT_SETTLED_HEADING)
    assert f'- **{settled}: ' in head
    assert f'- **{pending}: ' in others
    assert 'On origin/feature:' in others


def test_refs_without_fetched_refs_says_to_fetch(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / 'docs/preferences').mkdir(parents=True)
    git(tmp_path, 'init', '-q')
    monkeypatch.chdir(tmp_path)
    assert preferences.main(['view', '--refs', 'origin']) == 1
    assert 'git fetch --prune origin' in capsys.readouterr().err
