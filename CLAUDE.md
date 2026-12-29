@AGENTS.md

## Claude Code

- Step 4: start the app for a check with the `run-mediadesk` skill, never on the maintainer's settings or files.
- Step 5 is `/code-review` against `main` for bugs and, where the maintainer's `/spec-review` skill is installed,
  that against `main` for these rules and the spec (`docs/spec.md`, and `docs/tools.md` or `docs/agent.md` when the
  change is about them). Without the skill, compare the diff with them yourself. Add `/security-review` when the
  change touches keys, signing in, the agent, or how other programs are run.
- Step 6 is `/simplify`. The sub-agents of the reviews and of this step run on the `sonnet` model.
- The maintainer's own skills, where installed, take their details from `AGENTS.md`: `/after-merge` for step 8,
  `/release` (started by the maintainer only).
- Sub-agents and parallel sessions never switch branches in a shared checkout; work that needs its own branch gets
  its own worktree.
