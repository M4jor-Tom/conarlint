# python3 tools/registry.py | jq -c [--arg state ready|all] [--argjson count N] -f docs/next-task.jq
["ready", "needs_goldens", "needs_spec", "backlog", "conditional"] as $states |
$ARGS.named as $args | ($args.state // "ready") as $requested | ($args.count // 1) as $count |
if $requested != "all" and ($states | index($requested)) == null then error("state must be all or one of: \($states | join(", "))")
elif ($count | type != "number" or . < 1 or floor != .) then error("count must be a positive integer")
elif $args.preferLang != null and $args.onlyLang != null then error("use either preferLang or onlyLang")
elif ($args | keys - ["state", "count", "onlyLang", "preferLang"] | length) > 0 then error("unknown selector argument")
else . end |
(.phases | map(.id)) as $phases |
[.detections | to_entries[] | select(.value.work.status as $s | $states | index($s))] as $open |
if ($open | length) == 0 then {result:"exhausted"}
else
  (if $requested == "all" then $states[] else $requested end) as $state |
  [$open[] | select(.value.work.status == $state and ($args.onlyLang == null or .value.sonar.lang == $args.onlyLang))] |
  sort_by(.value.sonar.lang != $args.preferLang, .value.work.priority == null, .value.work.priority,
          (.value.feasibility.phase as $p | $phases | index($p)), .key) |
  if length == 0 then
    if $requested == "all" then empty else {result:"no_match", state:$state, onlyLang:$args.onlyLang,
      remainingByState: ($open | group_by(.value.work.status) | map({key:.[0].value.work.status, value:length}) | from_entries)} end
  else .[:$count][] | .value as $v | {result:"selected", action:(if $state == "ready" then "implement" elif $state == "needs_goldens" then "add_goldens" else "refine" end),
    id:.key, name:$v.sonar.name, lang:$v.sonar.lang, state:$state,
    preferredLanguageMatched:(if $args.preferLang == null then null else $v.sonar.lang == $args.preferLang end),
    rank:{priority:$v.work.priority, phase:$v.feasibility.phase, tieBreaker:.key}}
  end
end
