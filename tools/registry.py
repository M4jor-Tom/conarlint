"""Print the expanded detection registry from its checked-in sources (Python 3.11+)."""
from hashlib import sha256
import json
from pathlib import Path
import sys
import tomllib

DOCS = Path(__file__).resolve().parents[1] / 'docs'


def distinct(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f'duplicate JSON property: {key}')
        obj[key] = value
    return obj


def read_json(path):
    return json.loads(path.read_bytes(), object_pairs_hook=distinct)


def sources():
    return (read_json(DOCS / 'detections.json'), read_json(DOCS / 'detections.schema.json'),
            tomllib.loads((DOCS / 'research.toml').read_text()), tomllib.loads((DOCS / 'annex.toml').read_text()))


def expand(rows, schema, research, annex):
    rules = {}
    for key, row in rows.items():
        repo = key.split(':', 1)[0]
        lang = annex['repoAliases'].get(repo, repo)
        sonar = dict(repo=repo, lang=lang, langName=annex['languages'][lang], isExternal=False,
                     isTemplate=False, sysTags=[], securityStandards=[], requiredEntitlements=[]) | row['sonar']
        assessment = research['conclusions'][row['research']].copy()
        assessment['rationale'] = assessment['rationale'].replace('{name}', sonar['name'])
        assessment['inHoonarqubeCatalog'] = row.get('inHoonarqubeCatalog', False)
        if key in research['fixtures']:
            assessment['fixture'] = research['fixtures'][key]
        work = {'status': annex['initialStatus'][assessment['phase']]} | row.get('work', {})
        rules[key] = dict(sonar=sonar, feasibility=assessment, work=work)
    phases = [dict(id=p['const'], name=p['title'], gate=annex['phaseGates'][p['const']])
              for p in schema['$defs']['phase']['oneOf']]
    keys = ''.join(k + '\n' for k in sorted(rows)).encode()
    catalog = dict(annex['catalog'], total=len(rows), keysSha256=sha256(keys).hexdigest())
    return dict(formatVersion=1, catalog=catalog, research=research['method'], phases=phases,
                baselineRelease=annex['baselineRelease'], completionGate=annex['completionGate'], detections=rules)


if __name__ == '__main__':
    json.dump(expand(*sources()), sys.stdout, ensure_ascii=False)
    print()
