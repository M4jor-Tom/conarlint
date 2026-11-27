"""Run from the checkout with python -m tests.registry (jsonschema required)."""
from pathlib import Path

from jsonschema import Draft202012Validator

from hashlib import sha256
from tools.registry import evidence, expand, exported, read_json, sources, verified_keys

rows, schema, research, annex = sources()
Draft202012Validator.check_schema(schema)
Draft202012Validator(schema).validate(rows)
for name, data in [('research', research), ('annex', annex)]:
    Draft202012Validator({'$defs': schema['$defs'], '$ref': f'#/$defs/{name}'}).validate(data)

phases = [p['const'] for p in schema['$defs']['phase']['oneOf']]
assert len(phases) == len(set(phases))
assert set(phases) == annex['phaseGates'].keys() == annex['initialStatus'].keys(), 'phase metadata differs'
assert research['fixtures'].keys() <= rows.keys(), 'unknown fixture rule'
assert {r['research'] for r in rows.values()} == research['conclusions'].keys(), 'unknown or unused research ID'
assert list(rows) == sorted(rows)
# Independent pre-migration bytes; the history audit additionally uses cmp against the original blob.
assert sha256(exported()).hexdigest() == '40c74494dca6cc8ae306d7d84d3d9d67a1ab5e0398696058f8c11a39a20acde3'
providers, verified = evidence()
view = expand(rows, schema, research, annex, providers, verified)
rules = view['detections']
assert view['progress']['runnable'] == sum(bool(v['engines']) for v in rules.values())
assert view['progress']['runnable'] == view['progress']['verified'] + view['progress']['awaitingGoldens']
assert rules['javascript:S121']['work']['status'] == 'implemented'
assert {'sonarjs','oxlint'} <= set(rules['javascript:S121']['engines'])
assert rules['python:S1720']['work']['status'] == 'needs_goldens'
assert not rules['python:S1720']['work'].get('release')
# Native implementations use the same evidence path; catalog membership on its own is not runnable.
key = next(k for k in rows if rows[k].get('inHoonarqubeCatalog') and not rules[k]['engines'])
assert rules[key]['work']['status'] != 'needs_goldens'
native = expand(rows, schema, research, annex, {**providers, key: ['conarlint']}, verified)
assert native['detections'][key]['work']['status'] == 'needs_goldens'
assert native['progress']['runnable'] == view['progress']['runnable'] + 1
for key, row in rules.items():
    phase = row['feasibility']['phase']
    assert (phase == 'defer_status') == (row['sonar']['status'] == 'DEPRECATED'), key
    assert rows[key].get('work', {}).get('status') != annex['initialStatus'][phase], f'redundant work status: {key}'
implemented = {k for k, v in rules.items() if v['work']['status'] in ('completed', 'implemented')}
goldens = read_json(Path('goldens/expected.json'))
assert implemented == {g['rule'] for g in goldens}, 'registry/golden rule sets differ'
try:
    verified_keys(goldens[:1], [], Path('.'))
except ValueError:
    pass
else:
    raise AssertionError('unpaired golden accepted')
print('Validated roadmap:', view['progress'])
