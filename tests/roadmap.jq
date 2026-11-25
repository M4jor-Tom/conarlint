# jq -se -f tests/roadmap.jq community-rules.json goldens/expected.json docs/roadmap.json
.[0] as $catalog | .[1] as $goldens | .[2] as $plan |
INDEX($catalog.rules[]; .key) as $byKey |
[$plan.phases[].checks[]] as $checks |
$plan.formatVersion == 1 and $plan.catalog.total == $catalog.total and $plan.catalog.retrievedAt == $catalog.retrievedAt and
($plan.phases | map(.id)) == ["candidate_local", "needs_semantics", "needs_specialist", "not_standalone", "defer_status", "needs_spec"] and
($checks | length) == $catalog.total and ($checks | map(.key) | sort) == ($byKey | keys) and
all($checks[]; . as $r | .lang == $byKey[.key].lang and .name == $byKey[.key].name and ($plan.statuses | has($r.status)) and
  (if .status == "completed" then (.release | type == "string" and length > 0) else (has("release") | not) end)) and
([$checks[] | select(.status == "completed") | .key] | sort) == ($goldens | map(.rule) | unique) and
all($plan.phases[]; (.checks | length) > 0 and (.gate | type == "string" and length > 0))
