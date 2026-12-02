"""Coverage is an inventory of registered catalog rules, not a findings report."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve()


def coverage(root, *args):
    p = subprocess.run([binary, '--coverage', *args], cwd=root, capture_output=True, text=True,
                       env=os.environ | {'CONARLINT_TRACE': '1'}, check=False)
    assert p.returncode == 0 and not p.stderr, (p.returncode, p.stderr)
    return p.stdout.splitlines()


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    for name in ['broken.py', 'second.py', 'lib.rs', 'app.jsx', 'stub.pyi', 'unknown.zzz', 'README']:
        (root / name).write_bytes(b'\xff')
        (root / name).chmod(0)
    (root / 'conarlint.toml').write_text('[[ignore]]\npath = "generated/**"\n')
    (root / '.gitignore').write_text('*.java\n')
    (root / '.ignore').write_text('*.go\n')
    for name in ['generated/a.ts', 'a.java', 'a.go', 'node_modules/a.js']:
        path = root / name
        path.parent.mkdir(exist_ok=True)
        path.touch()
    (root / 'linked.sh').symlink_to(root / 'README')

    summary = coverage(root)
    counts = dict(line.split() for line in summary[1:])
    assert list(counts) == sorted(counts)
    assert counts == {'(none)': '0/0', '.jsx': '2/589', '.py': '5/543', '.pyi': '0/543',
                      '.rs': '0/152', '.toml': '0/0', '.zzz': '0/0'}, counts

    details = coverage(root, '--detailed', str(root))
    assert [line for line in details if not line.startswith('  ')] == summary
    groups = {}
    for line in details[1:]:
        key, value = line.split()
        if line.startswith('  '):
            assert key not in rules
            rules[key] = value
        else:
            rules = groups[key] = {}
    for ext, rules in groups.items():
        supported = sum(value != 'unsupported' for value in rules.values())
        assert counts[ext] == f'{supported}/{len(rules)}'
        assert list(rules) == sorted(rules)
    assert groups['.py']['python:S3358'] == 'sonarpython'
    assert any(key.startswith('pythonbugs:') for key in groups['.py'])
    assert groups['.jsx']['javascript:S121'] == 'oxlint'
    assert groups['.pyi'].keys() == groups['.py'].keys()
