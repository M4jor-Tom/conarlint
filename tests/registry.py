"""Run from the checkout with python -m tests.registry (jsonschema required)."""
from pathlib import Path

from jsonschema import Draft202012Validator

from tools.registry import expand, read_json, sources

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
rules = expand(rows, schema, research, annex)['detections']
for key, row in rules.items():
    phase = row['feasibility']['phase']
    assert (phase == 'defer_status') == (row['sonar']['status'] == 'DEPRECATED'), key
    assert rows[key].get('work', {}).get('status') != annex['initialStatus'][phase], f'redundant work status: {key}'
implemented = {k for k, v in rules.items() if v['work']['status'] in ('completed', 'implemented')}
goldens = read_json(Path('goldens/expected.json'))
assert implemented == {g['rule'] for g in goldens}, 'registry/golden rule sets differ'
print(f'Validated {len(rules)} unique IDs and {len(implemented)} implemented or released rules')
