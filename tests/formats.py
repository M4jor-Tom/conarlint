"""Check every file in the Git-filtered flake source, including documentation and plans."""
import json
from pathlib import Path
import sys
import tomllib

root = Path(sys.argv[1])
assert 'nix develop -c next-task' in (root / 'AGENTS.md').read_text(), 'missing agent entry point'
for path in root.rglob('*'):
    if (path.is_dir() and not path.is_symlink()) or '.git' in path.relative_to(root).parts:
        continue
    if path.relative_to(root).as_posix() in {'.gitignore', '.gitattributes', 'Cargo.lock', 'flake.lock', 'AGENTS.md'}:
        continue
    if path.suffix not in {'.toml', '.json', '.jq', '.rs', '.py', '.sh', '.java', '.js', '.ts', '.nix'}:
        sys.exit(f'Unsupported file format: {path}')
    if path.suffix in {'.toml', '.json'}:
        with path.open('rb') as stream:
            (tomllib if path.suffix == '.toml' else json).load(stream)
