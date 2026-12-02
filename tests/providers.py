"""Provider admission and binding checks on the packaged dispatcher."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

binary = Path(sys.argv[1]).resolve()
with TemporaryDirectory() as tmp:
    root = Path(tmp)

    def scan(*args):
        return json.loads(subprocess.check_output([binary, *args, root]))

    # Oxlint's minified-name heuristic must not drop a discovered input.
    config = root / 'conarlint.toml'
    config.write_text('[settings]\nmaxCognitiveComplexity = 1\ncontrolBodyBraces = "all"\n')
    paths = ['app.js', 'copy.min.js']
    for path in paths:
        (root / path).write_text('function f(x) { if (x) x++; if (x) x++; return x; }\n')
    rows = scan()
    assert sorted((r['path'], r['engine'], r['rule']) for r in rows) == [
        (path, engine, rule) for path in paths for engine, rule in
        [('oxlint', 'javascript:S121')] * 2 + [('sonarjs', 'javascript:S3776')]], rows
    for path in paths:
        (root / path).unlink()

    # A long banner changes the location, not the function's complexity or eligibility.
    config.write_text('[settings]\nmaxCognitiveComplexity = 1\n')
    script = 'function f(x) {\n  if (x) { x++; }\n  if (x) { x++; }\n}\n'
    index = root / 'index.js'
    for line, prefix in enumerate(['', '/*' + ' banner ' * 155 + '*/\n'], start=1):
        index.write_text(prefix + script)
        rows = scan('--rule', 'javascript:S3776')
        message = 'Refactor this function to reduce its Cognitive Complexity from 2 to the 1 allowed.'
        assert [(r['path'], r['engine'], r['startLine'], r['message']) for r in rows] == [
            ('index.js', 'sonarjs', line, message)], rows
    index.unlink()
    config.unlink()

    selected = scan('--engine-rules')
    assert selected['sonarpython'] == sorted('python:' + r for r in (
        'S3358', 'S1131', 'OneStatementPerLine', 'S1142', 'S3776', 'PhysicalFunctionLines')), selected['sonarpython']
    assert selected['sonarjs'] == ['javascript:S3776', 'typescript:S3776']
    assert selected['oxlint'] == [lang + ':' + key for lang in ('javascript', 'typescript')
                                  for key in ('PhysicalFunctionLines', 'S121')]
    assert selected['native'] == [lang + ':' + key for lang in ('javascript', 'python', 'typescript')
                                  for key in ('FileBytes', 'LineColumns', 'PhysicalFileLines')]
    assert set(selected) == {'oxlint', 'sonarjs', 'sonarpython', 'native'}, selected

    (root / 'pages').mkdir()
    # A file pragma must not be a back door for unselected rules or thresholds.
    script = ('/* eslint sonarjs/S1192: "warn", sonarjs/S3776: ["error", 1] */\n'
              + 'export function getStxticProps(x) {\n' + 'if (x) { x++; }\n' * 19
              + 'return ["word-test-", "word-test-", "word-test-"];\n}\n'
              + 'if (x) { a(); b(); } else c();\n')
    for ext in ['js', 'ts']:
        (root / f'pages/one.{ext}').write_text(script)
    (root / 'one.py').write_text('import pandas as pd\nframe = pd.DataFrame()\nresult = frame'
        + '.copy()' * 7 + '\ndef f(x):\n' + '    if x:\n        x += 1\n' * 19
        + '    return x\n\ndef slices():\n' + '    yield 1\n' * 4 + 'a(); b(); c()\n')
    policy = ('[settings]\nmaxCognitiveComplexity = 18\nmaxReturnsOrYields = 4\n'
              'maxStatementsPerLine = 3\ncontrolBodyBraces = "multi"\n'
              'consistentBranchBraces = false\n[settings.languages.typescript]\n'
              'maxCognitiveComplexity = 20\nconsistentBranchBraces = true\n')
    config.write_text(policy)

    def findings(rows, rule):
        return [(r['engine'], r['message']) for r in rows if r['rule'] == rule]

    rows = scan()
    for lang, engine in [('javascript', 'sonarjs'), ('python', 'sonarpython')]:
        assert findings(rows, lang + ':S3776') == [(engine,
            'Refactor this function to reduce its Cognitive Complexity from 19 to the 18 allowed.')], rows
    assert not findings(rows, 'typescript:S3776')
    assert not findings(rows, 'python:S1142') and not findings(rows, 'python:OneStatementPerLine')
    assert all(r['rule'] in selected[r['engine']] for r in rows), rows
    assert ('oxlint', "Expected { after 'else'.") in findings(rows, 'typescript:S121')
    assert ('oxlint', "Expected { after 'else'.") not in findings(rows, 'javascript:S121')
    config.write_text(policy.replace('= 20', '= 18'))
    moved = scan()
    assert findings(moved, 'typescript:S3776') == findings(rows, 'javascript:S3776')
    assert [r for r in moved if r['rule'] != 'typescript:S3776'] == rows
    config.write_text(policy.replace('= 20', '= 19').replace('Yields = 4', 'Yields = 3')
                      .replace('PerLine = 3', 'PerLine = 2'))
    equal = scan()
    assert not findings(equal, 'typescript:S3776')
    assert findings(equal, 'python:S1142') == [('sonarpython',
        'This function has 4 returns or yields, which is more than the 3 allowed.')]
    assert findings(equal, 'python:OneStatementPerLine') == [('sonarpython',
        'At most 2 statements are allowed per line, but 3 statements were found on this line.')]
    config.write_text(policy.replace('= 18', '= 1').replace('= 20', '= 2147483647')
                      .replace('"multi"', '"multi-line"').replace('= true', '= false'))
    endpoints = scan()
    for lang, engine in [('javascript', 'sonarjs'), ('python', 'sonarpython')]:
        assert findings(endpoints, lang + ':S3776') == [(engine,
            'Refactor this function to reduce its Cognitive Complexity from 19 to the 1 allowed.')]
    assert not findings(endpoints, 'typescript:S3776')
print('Packaged selection and language-specific policy bindings passed')
