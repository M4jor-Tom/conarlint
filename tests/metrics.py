"""Physical-unit and parser-span boundaries through the shipped scanner."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

binary = Path(sys.argv[1]).resolve()
with TemporaryDirectory() as tmp:
    root = Path(tmp)
    config = root / 'conarlint.toml'

    def scan(expected_engines, *args):
        p = subprocess.run([binary, *args, root], check=True, capture_output=True, text=True,
                           env={**os.environ, 'CONARLINT_TRACE': '1'})
        completed = [s.split()[1][:-1] for s in p.stderr.splitlines() if s.startswith('completed ')]
        assert completed == expected_engines, p.stderr
        return json.loads(p.stdout)

    assert scan([]) == []
    all_engines = ['oxlint', 'sonarjs', 'sonarpython', 'native']
    py = ['sonarpython', 'native']
    sample = root / 'sample.py'
    sample.write_bytes(b'# coding: latin-1\nname = "caf\xe9"  \n')
    trailing = scan(py, '--rule', 'python:S1131')
    assert [(r['path'], r['engine'], r['line']) for r in trailing] == [('sample.py', 'sonarpython', 2)]
    config.write_text('[settings]\nmaxFileBytes = 33\nmaxLineColumns = 14\n')
    rows = scan(py)
    assert [(r['rule'], r['message'], r.get('line')) for r in rows[:-1]] == [
        ('python:FileBytes', '34 bytes (maximum 33).', None),
        ('python:LineColumns', '17 source columns (maximum 14).', 1),
        ('python:LineColumns', '15 source columns (maximum 14).', 2)], rows
    assert rows[-1:] == trailing
    config.write_text('[settings]\nmaxFileBytes = 34\nmaxLineColumns = 17\n')
    assert scan(py) == trailing

    # Each triplet is two CP932 scalars but one UTF-8 scalar. Raw length,
    # UTF-8-first decoding and cookie-aware decoding give three different widths.
    sample.write_bytes(b'#!/usr/bin/python\r# coding: cp932\r#' + b'\xe2\x82\xac' * 9 + b' \r')
    config.write_text('[settings]\nmaxLineColumns = 19\n')
    assert [(r['message'], r['line']) for r in scan(py, '--rule', 'python:LineColumns')] == [
        ('20 source columns (maximum 19).', 3)]
    sample.unlink()
    # 3 scalars, 6 UTF-8 bytes before the first terminator. CRLF, LF, CR and a final CRLF.
    raw = '#\t😀\r\n\n#\r#\r\n'.encode()
    (root / 'unit.py').write_bytes(raw)
    config.write_text(f'[settings]\nmaxFileBytes = {len(raw)}\nmaxFileLines = 4\nmaxLineColumns = 3\n')
    assert scan(py) == []
    config.write_text(f'[settings]\nmaxFileBytes = {len(raw)-1}\nmaxFileLines = 3\nmaxLineColumns = 2\n')
    rows = scan(py)
    assert [(r['rule'], r['message'], r.get('line')) for r in rows] == [
        ('python:FileBytes', f'{len(raw)} bytes (maximum {len(raw)-1}).', None),
        ('python:LineColumns', '3 source columns (maximum 2).', 1),
        ('python:PhysicalFileLines', '4 physical lines (maximum 3).', None)], rows
    (root / 'unit.py').unlink()

    # The trailing comment after the body isn't in its span; the interior blank,
    # comment, multiline return and declaration are. Decorators are not counted.
    (root / 'fn.py').write_bytes(('@decorator\r\nasync def f():\r\n\r    # comment\n'
        '    if True:\n        return """a\nb"""\r\n# outside\n').encode())
    method = ('class C {\r@decorator\rm(\r) {\r\r // comment\r return "}";\r}\r}\r')
    (root / 'fn.ts').write_bytes(method.encode())
    # U+2028 is an ECMAScript line terminator but not a physical CR/LF break.
    (root / 'fn.js').write_text('const f = () => (\n\n// comment\na +\u2028 b\n\n);\n')
    policy = '[settings]\nmaxFunctionLines = 5\nmaxFileLines = 6\nmaxFileBytes = 1\n'
    config.write_text(policy)
    rows = scan(all_engines)
    assert [(r['path'], r['engine'], r['startLine'], r['message']) for r in rows
            if r['rule'].endswith(':PhysicalFunctionLines')] == [
        ('fn.js', 'oxlint', 1, 'Function spans 6 physical lines (maximum 5).'),
        ('fn.py', 'sonarpython', 2, 'Function spans 6 physical lines (maximum 5).'),
        ('fn.ts', 'oxlint', 3, 'Function spans 6 physical lines (maximum 5).')], rows
    lengths = [r for r in rows if r['rule'].endswith(':PhysicalFileLines')]
    assert [(r['path'], r['message']) for r in lengths] == [
        ('fn.py', '8 physical lines (maximum 6).'), ('fn.ts', '9 physical lines (maximum 6).')], rows
    assert [r['path'] for r in rows if r['rule'].endswith(':FileBytes')] == ['fn.js', 'fn.py', 'fn.ts']
    for r in rows:
        if r['rule'].endswith(':FileBytes'):
            assert r['message'] == f"{(root / r['path']).stat().st_size} bytes (maximum 1)."
    config.write_text(policy.replace('Lines = 5', 'Lines = 6'))
    assert scan(all_engines) == [r for r in rows if not r['rule'].endswith(':PhysicalFunctionLines')]
    config.write_text(policy + '[settings.languages.typescript]\nmaxFunctionLines = 6\n')
    assert scan(all_engines) == [r for r in rows if r['rule'] != 'typescript:PhysicalFunctionLines']
    assert scan(all_engines, '--rule', 'typescript:PhysicalFileLines') == [lengths[-1]]

    # Exceed the default MiB limit. The parser must still see the code after the banner.
    (root / 'fn.js').unlink()
    (root / 'fn.py').write_text('f = lambda x: (\n    x\n)\n')
    size = 1_048_576
    script = '/*' + 'x' * size + '*/\nfunction f(x) {\n if (x) x++;\n}\n'
    (root / 'fn.ts').write_text(script)
    config.write_text('[settings]\nmaxFunctionLines = 1\n')
    rows = scan(all_engines)
    assert [(r['rule'], r['engine'], r.get('line', r.get('startLine')), r['message']) for r in rows] == [
        ('python:PhysicalFunctionLines', 'sonarpython', 1, 'Function spans 3 physical lines (maximum 1).'),
        ('typescript:FileBytes', 'native', None, f'{len(script)} bytes (maximum {size}).'),
        ('typescript:LineColumns', 'native', 1, f'{size+4} source columns (maximum 120).'),
        ('typescript:PhysicalFunctionLines', 'oxlint', 2, 'Function spans 3 physical lines (maximum 1).'),
        ('typescript:S121', 'oxlint', 3, "Expected { after 'if' condition.")], rows
print('Packaged physical units, parser spans, inherited limits and dispatch passed')
