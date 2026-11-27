# python3 tools/registry.py | jq -c [--arg preferLang rust | --arg onlyLang rust] [--arg state ready] -f docs/next-task.jq
def actionable: IN("ready", "needs_spec", "backlog", "conditional", "needs_goldens");
$ARGS.named as $args | ($args.state // "ready") as $state |
if ($state | actionable | not) then error("state must be ready, needs_spec, backlog, conditional or needs_goldens")
elif $args.preferLang != null and $args.onlyLang != null then error("use either preferLang or onlyLang")
elif ($args | keys - ["state", "onlyLang", "preferLang"] | length) > 0 then error("unknown selector argument")
else . end |
(.phases | map(.id)) as $phases |
[.detections | to_entries[] | select(.value.work.status | actionable)] as $open |
[$open[] | select(.value.work.status == $state and ($args.onlyLang == null or .value.sonar.lang == $args.onlyLang))] |
sort_by(.value.sonar.lang != $args.preferLang, .value.work.priority == null, .value.work.priority,
        (.value.feasibility.phase as $p | $phases | index($p)), .key) | .[0] as $pick |
if ($open | length) == 0 then {result:"exhausted"}
elif $pick == null then {result:"no_match", state:$state, onlyLang:$args.onlyLang,
  remainingByState: ($open | group_by(.value.work.status) | map({key:.[0].value.work.status, value:length}) | from_entries)}
else $pick.value as $v | {result:"selected", action:(if $state == "ready" then "implement" elif $state == "needs_goldens" then "add_goldens" else "refine" end),
  id:$pick.key, name:$v.sonar.name, lang:$v.sonar.lang, state:$state,
  preferredLanguageMatched:(if $args.preferLang == null then null else $v.sonar.lang == $args.preferLang end),
  rank:{priority:$v.work.priority, phase:$v.feasibility.phase, tieBreaker:$pick.key}}
end
