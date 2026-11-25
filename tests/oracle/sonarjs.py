import json
from pathlib import Path
import subprocess
import sys

files = {}
rules = []
for language, ext in [('javascript', 'js'), ('typescript', 'ts')]:
    rules.append(dict(key='S121', language='JS_TS_LANGUAGE_' + ext.upper(),
                      configurations=[], fileTypeTargets=['FILE_TYPE_MAIN'],
                      analysisModes=['ANALYSIS_MODE_DEFAULT']))
    for name in ('valid', 'invalid'):
        path = Path('goldens', language, 'S121', f'{name}.{ext}')
        files[str(path.resolve(strict=True))] = (path, language, ext)

request = dict(configuration=dict(baseDir=str(Path.cwd()), skipAst=True), rules=rules,
               files={p: {'fileType': 'FILE_TYPE_MAIN'} for p in files})
reply = subprocess.check_output(['grpcurl', '-plaintext', '-emit-defaults', '-max-time', '120',
                                 '-proto', 'analyze-project.proto', '-d', '@', sys.argv[1],
                                 'sonarjs.analyzeproject.v1.AnalyzeProjectService/AnalyzeProjectUnary'],
                                input=json.dumps(request), text=True)
results = json.loads(reply)['files']
assert results.keys() == files.keys(), results.keys()
output = []
for p, (path, language, ext) in files.items():
    result = results[p]
    assert not (result.get('error') or result['parsingErrors'] or result['suppressedIssues']), result
    issues = []
    for i in result['issues']:
        assert (i['ruleId'], i['language'], i['ruleEslintKeys'], i['secondaryLocations']) == (
            'S121', 'ANALYSIS_LANGUAGE_' + ext.upper(), ['curly'], []), i
        issues.append(dict(message=i['message'], startLine=i['line'], startColumn=i['column'],
                           endLine=i['endLine'], endColumn=i['endColumn']))
    output.append(dict(rule=language + ':S121', path=str(path), issues=issues))
print(json.dumps(output, ensure_ascii=False, indent=2))
