"""Exercise settings at the CLI boundary, including the shared engine-rules dispatcher."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

binary = Path(sys.argv[1]).resolve()
with TemporaryDirectory() as tmp:
    parent = Path(tmp)
    root = parent / 'repo'
    root.mkdir()
    config = root / 'conarlint.toml'
    (parent / config.name).write_text('malformed!')
    nested = root / 'nested'
    nested.mkdir()
    (nested / config.name).write_text('malformed!')

    def run(*args, cwd=parent):
        return subprocess.run([binary, *args], cwd=cwd, capture_output=True,
                              env={**os.environ, 'CONARLINT_TRACE': '1'})

    def invalid(result, context):
        assert result.returncode == 2, result
        assert not result.stdout, result
        assert b'conarlint.toml' in result.stderr and context in result.stderr, result
        assert b'github.com' not in result.stderr and b'completed ' not in result.stderr, result

    # The same violation must still report outside the ignored paths. A broken JS file
    # also proves excluded inputs never reach an engine (not just filtered output).
    (root / 'generated').mkdir()
    (root / 'generated/broken.js').write_text('if (')
    samples = ['generated/example.py', 'nested/invalid.py', 'nested/example.py']
    for path in samples:
        (root / path).write_text('x = 1  \n')
    config.write_text('[[ignore]]\npath = "./generated/**"\n[[ignore]]\npath = "nested/invalid.*"\n')
    result = run(root)
    assert result.returncode == 0, result
    assert [(r['path'], r['rule']) for r in json.loads(result.stdout)] == [('nested/example.py', 'python:S1131')]
    for path in [*samples, 'generated/broken.js']:
        (root / path).unlink()
    config.unlink()

    for text in [None, '', '[settings]\nmaxFileBytes = 1048576']:
        if text is not None:
            config.write_text(text)
        result = run(root)
        assert result.returncode == 0 and json.loads(result.stdout) == [], result

    for text, context in [('[settings', b'line'), ('[settings]\nmaxFileLines=1\nmaxFileLines=2', b'maxFileLines'),
                          ('[settings.languages.python]\n' * 2, b'python'), ('[settings.languages.ruby]', b'ruby'),
                          ('[settings]\nmaxFileLines="2"', b'maxFileLines'),
                          ('[settings]\nmaxFileLines=2147483648', b'maxFileLines'),
                          ('[ignore]\npath="x"', b'ignore'), ('ignore=[["x"]]', b'ignore'), ('[[ignore]]', b'path'),
                          ('[[ignore]]\npath=2', b'path'), ('[[ignore]]\npath=""', b'path'),
                          ('[[ignore]]\npath="[abc"', b'[abc'), ('[[ignore]]\npath="../x"', b'path'),
                          ('[[ignore]]\npath="/x"', b'path'), ('[[ignore]]\npath="x"\nother=1', b'other')]:
        config.write_text(text)
        invalid(run(root), context)

    # A direct language declaration is a request even without files. All five
    # starting policies have coverage, but return/yield count has no TS binding.
    config.write_text('[settings.languages.typescript]\nmaxReturnsOrYields=3')
    for args in [(root,), ('--rule', 'python:S3776', root), ('--engine-rules', root)]:
        result = run(*args)
        assert result.returncode == 2 and not result.stdout and b'completed ' not in result.stderr, result
        assert all(part in result.stderr for part in [b'conarlint.toml', b'typescript', b'maxReturnsOrYields = 3',
                   b'https://github.com/M4jor-Tom/conarlint/issues/new\n']), result

    config.write_text('[settings]\nunknownSetting = 15')
    for args in [(root,), ('--rule', 'python:S3776', root), ('--engine-rules', root)]:
        invalid(run(*args), b'unknownSetting')
    invalid(run(cwd=root), b'unknownSetting')
    dump = run('--dump-detections', cwd=root)
    assert dump.returncode == 0 and json.loads(dump.stdout), dump.stderr

    config.unlink()
    config.mkdir()
    invalid(run(root), b'conarlint.toml')
    config.rmdir()

    # Exercise every supported default in a nonempty mixed scan. Pin the public
    # values independently of the generated reference and compare complete JSON.
    defaults = dict(maxCognitiveComplexity=15, maxFileBytes=1048576, maxFileLines=500,
                    maxFunctionLines=75, maxLineColumns=120, maxReturnsOrYields=3,
                    maxStatementsPerLine=1, controlBodyBraces='all', consistentBranchBraces=False)
    reference = json.loads(run('--settings-reference').stdout)
    assert {k: v['default'] for k, v in reference.items()} == defaults
    for key, definition in reference.items():
        assert {b['language'] for b in definition['bindings']} == set(definition['applicableLanguages'])
        if type(defaults[key]) is int:
            assert definition['allowed'] == {'min': 1, 'max': 2147483647}
    assert reference['controlBodyBraces']['allowed'] == ['all', 'multi', 'multi-line', 'multi-or-nest']

    for ext in ['py', 'ts']:
        prefix = '#' if ext == 'py' else '//'
        lines = []
        for score in range(18, 22):
            lines += ([f'def f{score}(x):'] + ['    if x: x += 1'] * score if ext == 'py' else
                      [f'function f{score}(x) {{'] + ['  if (x) { x++; }'] * score + ['}'])
        lines += [prefix] * (501 - len(lines))
        (nested / ('scores.' + ext)).write_text('\n'.join(lines) + '\n')
    (root / 'braces.js').write_text('if (x) f();\n')

    def findings():
        result = run(root)
        assert result.returncode == 0, result
        return json.loads(result.stdout)

    missing = findings()
    assert any(r['engine'] == 'oxlint' and r['rule'] == 'javascript:S121' for r in missing)
    config.touch()
    assert findings() == missing
    config.write_text('[settings]\n' + '\n'.join(f'{k} = {json.dumps(v)}' for k, v in defaults.items()))
    assert findings() == missing

    project = '[settings]\nmaxCognitiveComplexity = 18\nmaxFileLines = 500\n'
    override = '[settings.languages.typescript]\nmaxCognitiveComplexity = 20\n'
    config.write_text(project + override)
    rows = findings()
    for lang, engine, limit in [('python', 'sonarpython', 18), ('typescript', 'sonarjs', 20)]:
        assert [(r['engine'], r['message']) for r in rows if r['rule'] == lang + ':S3776'] == [
            (engine, f'Refactor this function to reduce its Cognitive Complexity from {score} to the {limit} allowed.')
            for score in range(limit + 1, 22)]
    assert [(r['path'], r['message']) for r in rows if r['rule'].endswith(':PhysicalFileLines')] == [
        ('nested/scores.' + ext, '501 physical lines (maximum 500).') for ext in ['py', 'ts']]
    config.write_text(override + '[settings]\nmaxFileLines = 500\nmaxCognitiveComplexity = 18\n')
    assert findings() == rows
    config.write_text(project + override.replace('= 20', '= 19'))
    moved = findings()
    assert [r for r in moved if r['rule'] != 'typescript:S3776'] == [r for r in rows if r['rule'] != 'typescript:S3776']
    assert [r['message'] for r in moved if r['rule'] == 'typescript:S3776'] == [
        f'Refactor this function to reduce its Cognitive Complexity from {score} to the 19 allowed.'
        for score in [20, 21]]
print('Packaged settings reference, preflight, defaults and mixed 18/19/20/21 boundary passed')
