# Run via nix run .#check-roadmap from the Git checkout. Requires local release tags.
set -euo pipefail
export LC_ALL=C
cd "$(git rev-parse --show-toplevel)"
nix flake check --no-update-lock-file .
root_uri=$(python3 -c 'from pathlib import Path; print("git+" + Path.cwd().as_uri())')
view=$(mktemp)
trap 'rm -f "$view"' EXIT
# Preserve the pinned one-row-per-line export bytes except for the retired membership field.
export CONARLINT_BIN
CONARLINT_BIN=$(nix build --no-link --print-out-paths .)/bin/conarlint
"$CONARLINT_BIN" --dump-detections > "$view"
git cat-file blob fe7e01579399ac49195f813c179a0b7c3bdd41fb |
  jq -Rr 'sub(", \"inHoonarqubeCatalog\": true"; "")' | cmp - "$view"
python3 tools/registry.py > "$view"
blob=$(jq -er '.catalog.gitBlob' "$view")
git cat-file blob "$blob" | jq -e --slurpfile view "$view" '
  (del(.rules) == ($view[0].catalog | del(.gitBlob, .keysSha256))) and
  ((.rules | INDEX(.key) | map_values(del(.key))) == ($view[0].detections | map_values(.sonar)))
  or error("registry differs from upstream catalog blob")' >/dev/null
claims=$(jq -er '[.detections | to_entries[] | select(.value.work.status == "completed")] | group_by(.value.work.release) | map({tag: .[0].value.work.release, keys: map(.key)})' "$view")
while IFS= read -r claim; do
  tag=$(jq -r .tag <<< "$claim")
  ref="refs/tags/$tag"
  git check-ref-format "$ref"
  rev=$(git rev-parse --verify "$ref^{commit}") || { echo "Missing release tag: $tag" >&2; exit 1; }
  git merge-base --is-ancestor "$rev" HEAD || { echo "$tag ($rev) is not in HEAD's history" >&2; exit 1; }
  flake="$root_uri?rev=$rev"
  nix flake check --no-update-lock-file "$flake"
  source=$(nix flake prefetch --no-update-lock-file --json "$flake" | jq -er .storePath)
  bin=$(nix build --no-update-lock-file --no-link --print-out-paths "$flake")/bin/conarlint
  [[ $("$bin" --version) == "conarlint ${tag#v}" ]] || { echo "Binary version disagrees with tag $tag" >&2; exit 1; }
  jq -en --argjson claim "$claim" --slurpfile manifest "$source/goldens/expected.json" '
    ($claim.keys - ($manifest[0] | map(.rule) | unique)) as $missing |
    if $missing == [] then true else error("\($claim.tag) lacks claimed rules: \($missing)") end' >/dev/null
  python3 -I "$source/tests/release.py" "$bin" "$source/goldens"
  printf 'Verified %s at %s\n' "$tag" "$rev"
done < <(jq -c '.[]' <<< "$claims")
