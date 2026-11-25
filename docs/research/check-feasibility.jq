# From repo root: jq -se -f docs/research/check-feasibility.jq community-rules.json docs/research/rule-feasibility.json
.[0] as $catalog | .[1].rules as $rows |
($catalog.rules | INDEX(.key)) as $by_key |
length == 2 and ($by_key | length) == $catalog.total and
($rows | map(.key) | sort) == ($by_key | keys) and
all($rows[]; . as $r |
  $r.lang == $by_key[$r.key].lang and
  (.disposition | IN("candidate_local", "needs_semantics", "needs_specialist", "not_standalone", "defer_status", "needs_spec")) and
  (.confidence | IN("low", "medium", "high")) and
  (.rationale | type == "string" and length > 0) and
  (.inHoonarqubeCatalog | type == "boolean") and
  ((.disposition == "defer_status") == ($by_key[$r.key].status == "DEPRECATED")) and
  (if has("fixture") then (.fixture | startswith("https://github.com/SonarSource/")) else true end))
