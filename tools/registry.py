"""Print the expanded detection registry from its checked-in sources (Python 3.11+)."""
from hashlib import sha256
from collections import defaultdict
import json
import os
import subprocess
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


def package(name):
    return Path(subprocess.check_output(['nix', 'build', '--no-link', '--print-out-paths',
                                         f'{DOCS.parent}#{name}'], text=True).strip())


def exported():
    binary = os.getenv('CONARLINT_BIN') or package('default') / 'bin/conarlint'
    return subprocess.check_output([binary, '--dump-detections'])


def sources():
    return (json.loads(exported(), object_pairs_hook=distinct), read_json(DOCS / 'detections.schema.json'),
            tomllib.loads((DOCS / 'research.toml').read_text()), tomllib.loads((DOCS / 'annex.toml').read_text()))


def verified_keys(cases, report, root):
    """Only an explicit passing sibling pair counts; incidental hits are not goldens."""
    pairs = defaultdict(set)
    findings = defaultdict(list)
    for row in report:
        findings[row['rule'], row['path']].append(row)
    for case in cases:
        key, p = case['rule'], Path(case['path'])
        fixture = root / p
        if p.parts[:1] != ('goldens',) or '..' in p.parts or fixture.resolve() != root.resolve() / p or not fixture.is_file():
            raise ValueError(f'{key}: missing or invalid golden path {p}')
        actual = findings[key, str(p)]
        expected = [dict(rule=key, path=str(p), **i) for i in case['issues']]
        if actual != expected or p.stem not in ('valid', 'invalid') or bool(actual) != (p.stem == 'invalid'):
            raise ValueError(f'{key}: golden mismatch at {p}')
        if p in pairs[key]:
            raise ValueError(f'{key}: duplicate fixture {p}')
        pairs[key].add(p)
    for key, paths in pairs.items():
        if len(paths) != 2 or len({(p.parent, p.suffix) for p in paths}) != 1:
            raise ValueError(f'{key}: expected sibling valid and invalid fixtures')
    return set(pairs)


def evidence():
    engines = read_json(Path(os.getenv('CONARLINT_ENGINE_RULES') or package('engineRules')))
    report = read_json(Path(os.getenv('CONARLINT_REFERENCE') or package('reference')))
    verified = verified_keys(read_json(DOCS.parent / 'goldens/expected.json'), report, DOCS.parent)
    providers = defaultdict(list)
    for engine, keys in engines.items():
        for key in keys:
            providers[key].append(engine)
    return providers, verified


def expand(rows, schema, research, annex, providers, verified):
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
        engines = providers.get(key, [])
        if work['status'] in ('implemented', 'completed') and key not in verified:
            raise ValueError(f'{key}: missing verification evidence')
        if key in verified and not engines:
            raise ValueError(f'{key}: verified rule has no runnable provider')
        if engines and work['status'] != 'completed':
            work['status'] = 'implemented' if key in verified else 'needs_goldens'
        rules[key] = dict(sonar=sonar, feasibility=assessment, work=work, engines=engines)
    phases = [dict(id=p['const'], name=p['title'], gate=annex['phaseGates'][p['const']])
              for p in schema['$defs']['phase']['oneOf']]
    keys = ''.join(k + '\n' for k in sorted(rows)).encode()
    catalog = dict(annex['catalog'], total=len(rows), keysSha256=sha256(keys).hexdigest())
    if not verified <= rows.keys():
        raise ValueError('verified keys outside the roadmap')
    runnable = {k for k in rows if providers.get(k)}
    progress = dict(total=len(rows), runnable=len(runnable), awaitingGoldens=len(runnable - verified),
                    verified=len(verified), released=sum(r['work']['status'] == 'completed' for r in rules.values()))
    return dict(formatVersion=2, progress=progress, catalog=catalog, research=research['method'], phases=phases,
                baselineRelease=annex['baselineRelease'], completionGate=annex['completionGate'], detections=rules)


if __name__ == '__main__':
    json.dump(expand(*sources(), *evidence()), sys.stdout, ensure_ascii=False)
    print()
