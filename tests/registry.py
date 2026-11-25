"""Validate the canonical inventory and cross-file claims before replaying tagged goldens."""
from hashlib import sha256
import json
from pathlib import Path
import sys

from jsonschema import Draft202012Validator


def distinct(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f'duplicate JSON property: {key}')
        obj[key] = value
    return obj


registry, schema, goldens = [json.loads(Path(path).read_bytes(), object_pairs_hook=distinct) for path in sys.argv[1:]]
Draft202012Validator.check_schema(schema)
Draft202012Validator(schema).validate(registry)
rules = registry['detections']
catalog = registry['catalog']
assert len(rules) == catalog['total'], 'catalog count differs'
assert sha256(''.join(k + '\n' for k in sorted(rules)).encode()).hexdigest() == catalog['keysSha256'], 'snapshot key set differs'
phases = [p['id'] for p in registry['phases']]
assert phases == ['candidate_local', 'needs_semantics', 'needs_specialist', 'not_standalone', 'defer_status', 'needs_spec'], 'phase order differs'
for key, row in rules.items():
    phase, status = row['feasibility']['phase'], row['work']['status']
    assert phase in phases and status in registry['statuses'], key
    assert (phase == 'defer_status') == (row['sonar']['status'] == 'DEPRECATED'), key
implemented = {k for k, v in rules.items() if v['work']['status'] in ('completed', 'implemented')}
assert implemented == {g['rule'] for g in goldens}, 'registry/golden rule sets differ'
print(f'Validated {len(rules)} unique IDs and {len(implemented)} implemented or released rules')
