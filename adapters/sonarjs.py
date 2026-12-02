"""Configure the pinned project bridge for one discovered language batch."""
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

bundle, node, grpc = sys.argv[1:]
bundle = Path(bundle)
batch = json.load(sys.stdin)
paths = {str(Path(p).absolute()): p for p in batch['paths']}
hook = json.loads((bundle / 'rules.json').read_text())
language = {'javascript': 'JS_TS_LANGUAGE_JS', 'typescript': 'JS_TS_LANGUAGE_TS'}[batch['language']]
rules = []
for key, options in batch['rules'].items():
    if key != hook['key'] or len(options) != 1 or type(options[0]) is not int:
        raise ValueError(f'unknown SonarJS binding: {key} {options}')
    rules.append(dict(hook, language=language, configurations=options,
                      fileTypeTargets=['FILE_TYPE_MAIN', 'FILE_TYPE_TEST']))


def file_type(relative):
    path = Path(relative)
    if {'test', 'tests', '__tests__'}.intersection(path.parts[:-1]) or path.stem.endswith(('.test', '.spec')):
        return 'FILE_TYPE_TEST'
    return 'FILE_TYPE_MAIN'


# filterSize compares UTF-8 bytes to 1000 * maxFileSize; zero is not unlimited at this pin.
input_kb = max(Path(path).stat().st_size // 1000 + 1 for path in paths)
request = dict(configuration=dict(baseDir=str(Path.cwd()), skipAst=True, sonarlint=True, detectBundles=False,
                                  maxFileSize=input_kb, jsTsExclusions={'values': []}, detectGeneratedCode=False,
                                  createTsProgramForOrphanFiles=True, skipNodeModuleLookupOutsideBaseDir=True),
               rules=rules, files={p: {'fileType': file_type(relative)} for p, relative in paths.items()})
with tempfile.TemporaryDirectory() as tmp:
    log = Path(tmp, 'bridge.log')
    with log.open('wb') as out:
        server = subprocess.Popen([node, bundle / 'package/bin/server.cjs', '0', '127.0.0.1', 'false', '0'],
                                  cwd=tmp, stdout=out, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 120
            while not (address := re.search(rb'^gRPC analyze-project server listening on (127\.0\.0\.1:\d+)$',
                                            log.read_bytes(), re.M)):
                if server.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError('bridge did not start')
                time.sleep(0.1)
            reply = subprocess.check_output([grpc, '-plaintext', '-emit-defaults', '-max-time', '600',
                                             '-max-msg-sz', '268435456', '-import-path', bundle,
                                             '-proto', 'analyze-project.proto', '-d', '@', address[1].decode(),
                                             'sonarjs.analyzeproject.v1.AnalyzeProjectService/AnalyzeProjectUnary'],
                                            input=json.dumps(request).encode())
            files = json.loads(reply)['files']
        except Exception:
            print(log.read_text(errors='replace')[-8000:], file=sys.stderr)
            raise
        finally:
            server.kill()
            server.wait()
if files.keys() != paths.keys():
    raise ValueError('incomplete SonarJS file inventory')
output = {}
for path, result in files.items():
    if result.get('error') or result['parsingErrors']:
        raise ValueError(f"{path}: {result.get('error') or result['parsingErrors']}")
    rows = output[paths[path]] = []
    for i in result['issues']:
        lang = {'ANALYSIS_LANGUAGE_JS': 'javascript', 'ANALYSIS_LANGUAGE_TS': 'typescript'}[i['language']]
        row = dict(rule=lang + ':' + i['ruleId'], message=i['message'])
        if i['line'] > 0:
            if i.get('endLine', 0) > 0 and i.get('endColumn', -1) >= 0 and i['column'] >= 0:
                row.update(startLine=i['line'], startColumn=i['column'], endLine=i['endLine'], endColumn=i['endColumn'])
            else:
                row['line'] = i['line']
        rows.append(row)
json.dump(output, sys.stdout)
