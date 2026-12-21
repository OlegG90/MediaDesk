# Instructions for agents

## Starting a task

1. **Analyse the requirements first.** Before writing code, work out what is asked for, what it changes for the user, and what is unclear. Compare it with [docs/spec.md](docs/spec.md) and with what the app already does.
2. **Decide where the functionality belongs.** Make it a module of its own by default. Make it part of the core only if it really applies to the whole app.
3. **Say which one it is and why**, in the plan or in the pull request.

A module is optional: it has a switch in System > Modules, it lives in files of its own, and the rest of the app works without it. The kinds of modules there are, and what one that is off does, are in [docs/spec.md](docs/spec.md) under "Layer 1"; how a tool plugs in is in [docs/tools.md](docs/tools.md). If none of those kinds fits, add a new kind instead of putting the functionality into the core.
