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
    help_text = subprocess.check_output([binary, '--help'], text=True)
    registry, = [line.removeprefix('Rules: ').split(', ') for line in help_text.splitlines() if line.startswith('Rules: ')]
    assert sorted(registry) == sorted(rules), f'CLI rules and golden rules differ: {sorted(set(registry) ^ rules)}'
    assert len({r['path'] for r in oracle}) == len(oracle), 'each rule must own its golden files'
    expected = []
    for rule in sorted(rules):
        rows = [row for row in oracle if row['rule'] == rule]
        paths = [Path(r['path']) for r in rows]
        assert len(paths) == 2 and {p.stem for p in paths} == {'valid', 'invalid'}, f'{rule}: expected valid and invalid fixtures'
        assert len({(p.parent, p.suffix) for p in paths}) == 1, f'{rule}: expected sibling fixtures of the same language'
        for row in rows:
            path = Path(row['path'])
            assert path.parts[0] == 'goldens' and '..' not in path.parts, f'{rule}: invalid fixture path: {path}'
            fixture = goldens.joinpath(*path.parts[1:])
            assert fixture.is_file() and fixture.resolve() == goldens.resolve().joinpath(*path.parts[1:]), f'{rule}: missing or linked fixture: {path}'
            assert isinstance(row['issues'], list) and bool(row['issues']) == (path.stem == 'invalid'), f'{rule}: wrong expected findings: {path}'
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
print(f'Passed: {len(rules)} CLI rules, {len(oracle)} fixtures, combined repository, empty/ignored inputs and CLI errors')
