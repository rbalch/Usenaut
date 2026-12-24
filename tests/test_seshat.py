"""Exercise the project setup against the Seshat CLI in the dev shell."""

import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def test_both_clients_have_the_pinned_skill(tmp_path: Path) -> None:
    subprocess.run(['git', 'init', '-q'], cwd=tmp_path, check=True)
    subprocess.run(['seshat', 'init'], cwd=tmp_path, check=True)
    for client in ('.agents', '.claude'):
        skill = Path(client, 'skills/seshat/SKILL.md')
        assert (ROOT / skill).read_bytes() == (tmp_path / skill).read_bytes()


def check(tmp_path: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ['make', '-f', str(ROOT / 'Makefile'), 'seshat-check'],
        check=False,
        cwd=tmp_path,
        capture_output=True,
        text=True,
    )


def test_check_accepts_empty_ledger_and_rejects_bad_findings(tmp_path: Path) -> None:
    subprocess.run(['git', 'init', '-q'], cwd=tmp_path, check=True)
    assert check(tmp_path).returncode == 0
    finding = tmp_path / 'ledger/findings/bad.json'
    finding.parent.mkdir(parents=True)
    finding.write_text('{}')
    result = check(tmp_path)
    assert result.returncode != 0
    assert 'bad' in result.stderr


def test_check_runs_promoted_controls(tmp_path: Path) -> None:
    subprocess.run(['git', 'init', '-q'], cwd=tmp_path, check=True)
    findings = tmp_path / 'ledger/findings'
    findings.mkdir(parents=True)
    ids = ['first', 'second', 'third']
    for key in ids:
        row = {
            'id': key,
            'feature': 'output',
            'rule': 'positive',
            'occurrence': key,
            'kind': 'checkable',
            'source': 'spec.md',
            'evidence': 'Negative value',
            'correction': 'Reject it',
        }
        (findings / f'{key}.json').write_text(json.dumps(row))
    controls = tmp_path / 'ledger/controls'
    controls.mkdir()
    decision = {
        'rule': 'positive',
        'source': 'spec.md',
        'decision': 'Check the sign',
        'findings': ids,
        'target': 'positive',
        'proof': 'proof.py',
    }
    (controls / 'positive.json').write_text(json.dumps(decision))
    proof = tmp_path / 'proof.py'
    proof.write_text(
        'import unittest\n'
        'def positive(value): return value > 0\n'
        'class Proof(unittest.TestCase):\n'
        '    def test_rejects_bad(self): self.assertFalse(positive(-1))\n'
        '    def test_accepts_good(self): self.assertTrue(positive(1))\n'
    )
    result = check(tmp_path)
    assert result.returncode == 0, result.stderr
    proof.write_text(proof.read_text().replace('value > 0', 'True'))
    assert check(tmp_path).returncode != 0


def test_seshat_paths_do_not_conflict_with_local_output(tmp_path: Path) -> None:
    subprocess.run(['git', 'init', '-q'], cwd=tmp_path, check=True)
    (tmp_path / '.gitignore').write_bytes((ROOT / '.gitignore').read_bytes())
    records = [
        'features/result-filter/spec.md',
        'features/build/acceptance.py',
        'features/tasks/baseline.json',
        'ledger/controls/review.json',
        'ledger/controls/result-filter.json',
    ]
    private = [
        'result-filter',
        'review.json',
        'build/log',
        'tasks/notes',
        'features/build/.env',
        'ledger/controls/key.json',
    ]
    result = subprocess.run(
        ['git', 'check-ignore', '--', *records, *private], cwd=tmp_path, check=True, capture_output=True, text=True
    )
    assert result.stdout.splitlines() == private
