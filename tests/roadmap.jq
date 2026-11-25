# jq -se -f tests/roadmap.jq community-rules.json goldens/expected.json docs/roadmap.json docs/research/rule-feasibility.json
.[0] as $catalog | .[1] as $goldens | .[2] as $plan |
INDEX($catalog.rules[]; .key) as $byKey |
[$plan.phases[].checks[]] as $checks |
# An intersection alone can silently hide a missing key. Require it to exhaust all three inventories.
.[3].rules as $research | INDEX($research[]; .key) as $assessed |
[$checks[] | .key as $k | select(($byKey | has($k)) and ($assessed | has($k))) | $k] | unique as $intersection |
({catalog: $catalog.rules, roadmap: $checks, feasibility: $research} | with_entries(.value |= map(.key))) as $keys |
(if all($keys[]; sort == $intersection) then true else
   error("Rule inventory mismatch: " + ($keys | map_values({outsideIntersection: (unique - $intersection),
     duplicates: (group_by(.) | map(select(length > 1) | .[0]))}) | tojson)) end) and
all($intersection[]; type == "string" and length > 0) and
$plan.formatVersion == 1 and $plan.catalog.total == $catalog.total and $plan.catalog.retrievedAt == $catalog.retrievedAt and
($plan.phases | map(.id)) == ["candidate_local", "needs_semantics", "needs_specialist", "not_standalone", "defer_status", "needs_spec"] and
($intersection | length) == $catalog.total and
all($checks[]; . as $r | .lang == $byKey[.key].lang and .name == $byKey[.key].name and ($plan.statuses | has($r.status)) and
  (if .status == "completed" then (.release | type == "string" and length > 0) else (has("release") | not) end)) and
([$checks[] | select(.status | IN("implemented", "completed")) | .key] | sort) == ($goldens | map(.rule) | unique) and
all($plan.phases[]; (.checks | length) > 0 and (.gate | type == "string" and length > 0))
