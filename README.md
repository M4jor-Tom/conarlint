# Conarlint

Conarlint scans a local repository and prints JSON findings for three Python rules. It uses the [Hoonarqube v0.11.1 Rust engine](https://github.com/openhoo/hoonarqube/releases/tag/v0.11.1). No Sonar account, server, or project build is required. This release supports **x86_64-linux** with Nix flakes enabled.

```sh
nix run . -- /path/to/repo
nix run . -- --rule python:S3358 /path/to/repo
nix flake check
```

| Supported key | What the fixtures check |
|---|---|
| `python:S1131` | A clean CRLF file passes; trailing spaces on the last line without a newline produce a line issue. |
| `python:OneStatementPerLine` | An inline ellipsis function passes; three calls on one line produce one issue, not three. |
| `python:S3358` | A conditional inside a comprehension is exempt; a nested conditional in an arithmetic operand reports an exact range, even after an emoji. |

The input defaults to the current directory. The scanner reads regular `*.py` files, honors `.gitignore` and `.ignore`, skips `.git`, `.venv`, and `__pycache__`, and does not follow file symlinks. Output paths are relative to the scanned root. Lines start at 1; columns, when present, are UTF-16 offsets starting at 0 with an exclusive end. An empty array means no findings. Exit `0` means the scan succeeded, even with findings; exit `2` means a usage or scan error. For a CI gate, use `set -o pipefail; nix run . -- . | jq -e 'length == 0'` in Bash.

The [rule roadmap](docs/roadmap.json) lists every check in the catalog snapshot. To see the next proposed batch:

```sh
jq -r '.phases[].checks[] | select(.status == "next") | [.key, .name] | @tsv' docs/roadmap.json
```

## What is verified

Each rule has an original `valid.py` and `invalid.py` in [goldens/](goldens/). `nix flake check` runs the released **Sonar Python analyzer 5.33.0.48743** check classes individually on these inputs and compares their output with [expected.json](goldens/expected.json). It also runs the packaged CLI on individual rule selections and on the combined fixture repo, rejecting extra or missing findings and mismatched paths, primary locations or messages. To inspect a fresh reference without updating any goldens:

```sh
jq . "$(nix build --no-link --print-out-paths .#reference)"
```

This is a fixed three-rule reporting profile, **not SonarQube Server parity**. `--rule` filters reported findings; the underlying engine may evaluate other rules. The CLI reports primary locations only, not secondary locations or fixes. Notebooks, project quality profiles, and other languages are outside this release. A matching finding on these fixtures does not guarantee matching behavior on every repository. The official analyzer is used for tests only; ordinary scans run locally without Java.
