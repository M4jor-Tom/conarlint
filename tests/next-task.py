"""Exercise the public jq command on a deliberately unordered inventory."""
import json
import subprocess
import sys


def row(lang, status='ready', phase='local', **work):
    return dict(sonar=dict(lang=lang, name='example'), feasibility=dict(phase=phase),
                work=dict(status=status, **work))


def picks(rows, **args):
    command = ['jq', '-ce']
    for key, value in args.items():
        command.extend(['--argjson', key, json.dumps(value)])
    output = subprocess.check_output(command + ['-f', sys.argv[1]], text=True,
        input=json.dumps(dict(phases=[{'id': 'local'}, {'id': 'semantic'}], detections=rows)))
    return [json.loads(line) for line in output.splitlines()]


def run(rows, **args):
    only, = picks(rows, **args)
    return only


rows = {'z:b': row('ts'), 'z:a': row('ts'), 'a:c': row('ts', phase='semantic'),
        'z:p': row('py', priority=2), 'z:q': row('py', priority=1),
        'a:r': row('rust', 'needs_spec', priority=1), 'z:done': row('rust', 'implemented')}
assert run(rows)['id'] == 'z:q'
assert run(rows, preferLang='ts')['id'] == 'z:a'
assert run(dict(reversed(list(rows.items()))), onlyLang='ts')['id'] == 'z:a'
fallback = run(rows, preferLang='rust')
assert fallback['id'] == 'z:q' and fallback['preferredLanguageMatched'] is False
missing = run(rows, onlyLang='rust')
assert missing['result'] == 'no_match' and missing['remainingByState'] == {'ready': 5, 'needs_spec': 1}
research = run(rows, onlyLang='rust', state='needs_spec')
assert (research['id'], research['action']) == ('a:r', 'refine')
assert run({'a': row('py', 'conditional')})['result'] == 'no_match'
assert run({'a': row('py', 'backlog')}, state='backlog')['action'] == 'refine'
assert run({'a': row('py', 'conditional')}, state='conditional')['action'] == 'refine'
finished = ['completed', 'implemented', 'deferred', 'not_planned']
assert run({s: row('py', s) for s in finished})['result'] == 'exhausted'
fixture = {'python:S1': row('py', status='needs_goldens')}
assert run(fixture)['result'] == 'no_match'
assert run(fixture, state='needs_goldens')['action'] == 'add_goldens'
assert [p['id'] for p in picks(rows, state='ready', count=3)] == ['z:q', 'z:p', 'z:a']
assert [p['id'] for p in picks(rows, state='all', count=2)] == ['z:q', 'z:p', 'a:r']
print('Selector: deterministic ranking, soft/strict language, refinement and empty outcomes passed')
