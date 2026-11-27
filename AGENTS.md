# Finding the next task

From the repository root, run:

```sh
nix develop -c next-task
```

The table shows one ranked rule per nonempty state and what to do next. Inside `nix develop`, run `next-task` directly. To narrow the table or see more rules:

```sh
next-task --state needs_goldens           # one rule needing valid and invalid fixtures
next-task --count 3                       # up to three rules per nonempty state
next-task --state needs_goldens --count 5 # up to five rules in just this state
```

States: `ready`, `needs_goldens`, `needs_spec`, `backlog`, `conditional`. The selector is read-only; it does not claim a task or change its status.
