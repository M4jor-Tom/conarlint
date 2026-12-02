"""Human-readable devshell frontend to the roadmap selector."""
import argparse
import json
import subprocess

from registry import DOCS, evidence, expand, sources

ACTIONS = {
    'ready': 'Implement',
    'needs_goldens': 'Add valid and invalid fixtures',
    'needs_spec': 'Specify when to report',
    'backlog': 'Define the detection scope',
    'conditional': 'Determine the prerequisites',
}
parser = argparse.ArgumentParser(prog='next-task',
                                 description='Show the highest-ranked tasks in each nonempty roadmap state.')
parser.add_argument('--state', choices=ACTIONS, help='show only this state')
parser.add_argument('--count', type=int, default=1, metavar='N', help='maximum tasks per state (default: 1)')
args = parser.parse_args()
if args.count < 1:
    parser.error('--count must be a positive integer')

command = ['jq', '-c', '--arg', 'state', args.state or 'all', '--argjson', 'count', str(args.count),
           '-f', DOCS / 'next-task.jq']
result = subprocess.check_output(command, input=json.dumps(expand(*sources(), *evidence())), text=True)
rows = [('STATE', 'RULE', 'NEXT ACTION')]
for line in result.splitlines():
    pick = json.loads(line)
    if pick['result'] == 'selected':
        state = pick['state']
        rows.append((state, pick['id'], f"{ACTIONS[state]}: {pick['name']}"))
if len(rows) == 1:
    print(f'No tasks in state {args.state}.' if args.state else 'No actionable tasks.')
else:
    state_width, rule_width = (max(len(row[i]) for row in rows) for i in (0, 1))
    for state, rule, action in rows:
        print(f'{state:<{state_width}}  {rule:<{rule_width}}  {action}')
