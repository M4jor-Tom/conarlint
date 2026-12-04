"""Black-box checks of the shipped dispatcher, never individual engine executables."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary, source = sys.argv[1], Path(sys.argv[2])


def scan(repo, *args):
    p = subprocess.run([binary, *args, repo], env={**os.environ, 'CONARLINT_TRACE': '1'},
                       capture_output=True, text=True, check=True)
    return json.loads(p.stdout), [(s.split()[1][:-1], int(s.split()[4])) for s in p.stderr.splitlines()
                                 if s.startswith('completed ')]


with tempfile.TemporaryDirectory(prefix='scan repo with spaces ') as tmp:
    root = Path(tmp)
    assert scan(root) == ([], [])
    typo = 'javascript:S12I'  # Capital I instead of the final digit in S121.
    p = subprocess.run([binary, '--rule', typo, source / 'javascript/S121'], capture_output=True, text=True)
    assert p.returncode == 2, f'unknown --rule {typo} exited {p.returncode}: {p.stdout!r} {p.stderr!r}'
    assert not p.stdout and typo in p.stderr and 'unknown' in p.stderr.lower(), p
    shutil.copytree(source, root / 'goldens')
    (root / '.gitignore').write_text('ignored.py\n')
    (root / 'ignored.py').write_text('unseen = 1  \n')
    (root / 'linked.py').symlink_to(root / 'ignored.py')
    rows, engines = scan(root)
    assert engines == [('oxlint', 7), ('sonarjs', 0), ('sonarpython', 5), ('native', 0)], engines
    assert {r['engine'] for r in rows} == {'oxlint', 'sonarpython'}
    assert rows == json.loads((source / 'all.json').read_text()), 'full CLI snapshot differs'
    cases = json.loads((source / 'expected.json').read_text())
    for rule in {case['rule'] for case in cases}:
        pair = [Path(c['path']) for c in cases if c['rule'] == rule]
        assert len(pair) == 2 and {p.stem for p in pair} == {'valid', 'invalid'}
        assert len({(p.parent, p.suffix) for p in pair}) == 1
        assert all(p.parts[0] == 'goldens' and '..' not in p.parts and (root / p).is_file() for p in pair)
    for case in cases:
        actual = [r for r in rows if (r['path'], r['rule']) == (case['path'], case['rule'])]
        assert actual == [dict(path=case['path'], rule=case['rule'], **i) for i in case['issues']], case
        assert bool(actual) == (Path(case['path']).stem == 'invalid'), case
    for rule in ['javascript:S121', 'python:S1131']:
        assert scan(root, '--rule', rule)[0] == [r for r in rows if r['rule'] == rule]
    # Formerly overlapping reporters are no longer selected. Keep the fixture
    # and verify exactly which reporter and range survive the policy change.
    overlap = [r for r in rows if r['path'].startswith('goldens/overlap/')]
    assert [(r['path'], r['rule'], r['engine'], r['startLine'], r['startColumn'], r['endLine'], r['endColumn'])
            for r in overlap] == [('goldens/overlap/invalid.js', 'javascript:S121', 'oxlint', 2, 13, 2, 22)]
    for args in [['--rule', 'not-qualified', tmp], [root / 'missing']]:
        p = subprocess.run([binary, *args], capture_output=True)
        assert p.returncode == 2 and not p.stdout and p.stderr
    with tempfile.TemporaryDirectory() as single:
        sample = Path(single, 'arbitrary name.py')
        sample.write_text('def foo():\n    return 1  \n')
        found, engines = scan(single)
        assert engines == [('sonarpython', 1), ('native', 0)]
        assert [r['engine'] for r in found if r['rule'] == 'python:S1131'] == ['sonarpython']
        sample.write_bytes(b'\xff')
        failed = subprocess.run([binary, single], capture_output=True)
        assert failed.returncode == 2 and not failed.stdout and any(e.encode() in failed.stderr for e, _ in engines)
print('Packaged engine order, golden findings, overlap, output filtering and input discovery passed')
