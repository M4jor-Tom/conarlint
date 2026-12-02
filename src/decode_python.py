"""Decode one source buffer without executing it or translating line endings."""
import sys
import tokenize

raw = sys.stdin.buffer.read()
try:
    encoding, _ = tokenize.detect_encoding(iter(raw.splitlines(keepends=True)).__next__)
    sys.stdout.buffer.write(raw.decode(encoding).encode('utf-8'))
except (LookupError, SyntaxError, UnicodeError) as error:
    sys.exit(str(error))
