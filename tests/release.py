"""Black-box checks. Usage: python3 tests/release.py /absolute/path/to/conarlint"""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary = sys.argv[1]
goldens = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).resolve().parents[1] / 'goldens'
oracle = json.loads((goldens / 'expected.json').read_text())


def scan(*args):
    return json.loads(subprocess.check_output([binary, *args]))


with tempfile.TemporaryDirectory(prefix='repo with spaces ') as tmp:
    repo = Path(tmp)
    assert scan(tmp) == []
    shutil.copytree(goldens, repo / 'goldens')
    rules = {row['rule'] for row in oracle}
    assert len(rules) == 3
    expected = []
    for rule in sorted(rules):
        rows = [row for row in oracle if row['rule'] == rule]
        assert {Path(r['path']).name: len(r['issues']) for r in rows} == {'valid.py': 0, 'invalid.py': 1}
        findings = [dict(rule=rule, path=row['path'], **{k: v for k, v in issue.items() if k != 'secondary'})
                    for row in rows for issue in row['issues']]
        assert scan('--rule', rule, tmp) == findings, rule
        expected.extend(findings)
    (repo / '.gitignore').write_text('ignored.py\n')
    (repo / 'ignored.py').write_text('x = 1  \n')
    (repo / 'skip.py').symlink_to(repo / 'ignored.py')
    assert scan(tmp) == sorted(expected, key=lambda f: f['path'])
    for args in [['--rule', 'python:unknown', tmp], [str(repo/'missing')]]:
        p = subprocess.run([binary, *args], capture_output=True)
        assert p.returncode == 2 and not p.stdout and p.stderr, args
print('Passed: three isolated rules, six fixtures, combined repository, empty/ignored inputs and CLI errors')
