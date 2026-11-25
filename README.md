# Conarlint

Conarlint scans a local repository and prints JSON findings for Python, JavaScript and TypeScript. It uses [Hoonarqube v0.11.1](https://github.com/openhoo/hoonarqube/releases/tag/v0.11.1) for Python and Oxlint for the JS/TS brace rule. No Sonar account, server, or project build is required. Supports **x86_64-linux** with Nix flakes enabled.

```sh
nix run . -- /path/to/repo
nix run . -- --rule python:S3358 /path/to/repo
nix flake check
```

From another repository, run `nix run ~/repos/conarlint -- .`. The target repository does not need a flake.

| Supported key | What the fixtures check |
|---|---|
| `python:S1131` | A clean CRLF file passes; trailing spaces on the last line without a newline produce a line issue. |
| `python:OneStatementPerLine` | An inline ellipsis function passes; three calls on one line produce one issue, not three. |
| `python:S3358` | A conditional inside a comprehension is exempt; a nested conditional in an arithmetic operand reports an exact range, even after an emoji. |
| `python:S1142` | A function with three returns passes even when it contains a nested function with its own return. Four returns or yields in one function exceed the default limit. |
| `javascript:S121` | Control bodies require braces, including a dangling `else` and an empty `while` body. A braced `else if` chain passes. |
| `typescript:S121` | A typed `for...of` and a single-line `if` report on their unbraced bodies, with UTF-16 columns. |

The input defaults to the current directory. The scanner reads `.py`, `.js`, `.jsx`, `.mjs`, `.cjs`, `.ts`, `.tsx`, `.mts` and `.cts`. It honors `.gitignore` and `.ignore`, skips `.git`, `.venv`, `__pycache__` and `node_modules`, and does not follow file symlinks. Output paths are relative to the scanned root. Lines start at 1; columns, when present, are UTF-16 offsets starting at 0 with an exclusive end. An empty array means no findings. Exit `0` means the scan succeeded, even with findings; exit `2` means a usage or scan error. For a CI gate, use `set -o pipefail; nix run . -- . | jq -e 'length == 0'` in Bash.

## Select the next detection

The [registry](docs/detections.json) is keyed by the **full** detection ID, e.g. `.detections["python:S1142"]`. Each record separates upstream `sonar` metadata, `feasibility`, and Conarlint `work`; Sonar's `READY` is not Conarlint's `ready`. To list both vocabularies and their meanings, run `jq '."$defs" | {sonar: .sonarStatus.oneOf, work: .workStatus.oneOf}' docs/detections.schema.json`.

```sh
jq -c --arg preferLang rust -f docs/next-task.jq docs/detections.json
jq -c --arg onlyLang py --arg state backlog -f docs/next-task.jq docs/detections.json
```

The first command selects a `ready` implementation task, preferring Rust but allowing fallback. The second selects a Python **refinement** task, without fallback. Use `sonar.lang` identifiers (`py`, `js`, `ts`, `rust`, etc.). `needs_spec`, `backlog`, and `conditional` requests return `refine`; only mark a detection `ready` after reviewing its behavior, reference analyzer, and fixture boundaries. Give a reviewed item an optional positive integer `work.priority` (smaller wins). After filtering by state and any strict language, the order is preferred language, explicit priority, phase order, then ID. The selector is read-only and never recommends a release.

A `no_match` result includes counts of unfinished work across all languages; `exhausted` means none remains in scope. Neither is an error. Implemented, released, deferred and not-planned checks are excluded.

## Audit the roadmap and its Git release claims

Run `nix run .#check-roadmap` from this checkout on x86_64-linux. CI must fetch the release tags and their history. A missing tag fails the audit; it is never replaced with a branch or silently fetched.

- The [schema](docs/detections.schema.json) validates the registry. The audit rejects duplicate keys and verifies the source snapshot's count and SHA-256 of sorted IDs (UTF-8, one per line with a final LF). Update the checksum only when deliberately refreshing the upstream catalog.
- The current CLI's advertised rules must match the `completed` (tagged) and `implemented` (not yet released) roadmap entries and golden manifest. Each implemented rule needs distinct, real `valid` and `invalid` source files: the first must produce no findings and the second at least one expected finding. Planned rules need no goldens.
- For each claimed release, the audit resolves `refs/tags/<release>` to a commit in `HEAD`'s history, checks the binary version, runs that commit's locked Nix checks, and replays its goldens with its own binary. Later code cannot provide evidence for an earlier release. The audit prints the verified commit IDs and exits nonzero on failure.

`nix flake check` covers the current snapshot; only `nix run .#check-roadmap` also verifies Git history.

## What is verified

Each rule has its own valid and invalid source in [goldens/](goldens/). `nix flake check` compares [expected.json](goldens/expected.json) with the released **Sonar Python 5.33.0.48743** check classes and **SonarJS 14.6.0.46571**. The latter runs on sandbox loopback with only [S121 (ESLint `curly`)](https://github.com/SonarSource/SonarJS/blob/b5adf957c1f021ed3ceb78f04be9c7b701a86945/packages/analysis/src/jsts/rules/S121/index.ts) enabled. It also runs the packaged CLI on individual rule selections and on the combined fixture repo, rejecting extra or missing findings and mismatched paths, primary locations or messages. To inspect a fresh reference without updating any goldens:

```sh
jq . "$(nix build --no-link --print-out-paths .#reference)"
```

This is a fixed six-rule reporting profile, **not SonarQube Server parity**. `--rule` filters reported findings; the underlying engine may evaluate other rules. The CLI reports primary locations only, not secondary locations or fixes. Notebooks, project quality profiles, and other languages are outside this release. A matching finding on these fixtures does not guarantee matching behavior on every repository. The official analyzers are used for tests only; ordinary scans run locally without a Sonar server or Java.
