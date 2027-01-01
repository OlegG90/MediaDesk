# Working on Media Desk

Instructions for coding agents (and people) changing this repository. The rules are here; `CLAUDE.md` only adds what is specific to Claude Code.

## The project

Media Desk (`mediadesk.exe`) is a portable Windows 11 app for work on media files: video, audio, subtitles and books, in local and network folders. It isn't a player, and it doesn't replace Jellyfin or Navidrome. What it does is specified in [docs/spec.md](docs/spec.md); the order of work is in [docs/roadmap.md](docs/roadmap.md), the agent in [docs/agent.md](docs/agent.md), the tools on files in [docs/tools.md](docs/tools.md), the checks in [docs/checks.md](docs/checks.md), Calibre libraries in [docs/calibre.md](docs/calibre.md), the reasons in [docs/decisions.md](docs/decisions.md), the words in [CONTEXT.md](CONTEXT.md).

| Path | What |
|---|---|
| `crates/media-core` | The core without Tauri: the virtual library, the scanner, settings, renaming, tags, checks |
| `apps/mediadesk/src` | The app: Tauri commands, the agent, catalogs, tools |
| `apps/mediadesk/ui` | The page: TypeScript with no framework |
| `docs` | The spec: where a rule of behaviour is decided. The README only summarises it |
| `scripts` | `clean.mjs`, `make_icons.py` |

## Rules

- **`docs/` changes with the code**, in the same branch. A decision goes into `docs/decisions.md`, not only into the board.
- **One word, one meaning:** the terms of [CONTEXT.md](CONTEXT.md) are used in code, docs and the window; a new one is added there.
- **An approved spec before product code.** A new area is written into the spec and approved by the maintainer first. Throwaway probes go on `spike/…` branches.
- **A module by default.** New functionality is a module of its own; it is part of the core only if it really applies to the whole app. Say which one it is and why, in the plan or in the pull request. A module is optional: it has a switch in System > Modules, it lives in files of its own, and the rest of the app works without it. The kinds of modules there are, and what one that is off does, are in [docs/spec.md](docs/spec.md) under "Layer 1"; how a tool plugs in is in [docs/tools.md](docs/tools.md). If none of those kinds fits, add a new kind instead of putting the functionality into the core.
- **A mockup before UI code.** A change of the window is shown to the maintainer as a mockup and approved first.
- **Nothing changes files unseen.** Renaming, moving and writing tags show what will happen and wait for the user.
- **Made-up data only.** Tests and trial runs use folders and files made for them, never the maintainer's media, catalogs or accounts. Keys of catalogs are in Windows Credential Manager, which every copy of the app shares.
- **The repository is public.** No keys, passwords, names of hosts, or paths with a user's name in code, tests, docs, commits or pull requests.
- **English** in everything written into the repository; talk to the maintainer in Ukrainian.
- Deleting files, branches or data the task didn't create needs the maintainer's word.

## Workflow

0. **Record first, then do.** The task has a ticket on the board before the first edit: `todo`, with a description and acceptance criteria. Set it to `progress` before starting. No ticket, no work; a small fix needs one line. Work found on the way gets a ticket of its own.
1. **Requirements.** Work out what is asked for, what it changes for the user, and what is unclear. Compare it with the spec and with what the app already does. Ask before writing code.
2. **Sync:** `git fetch`, switch to `main`, `git pull --ff-only`. If there are uncommitted changes, stop and ask; never stash or discard them silently. When someone else may be working in the same checkout, use a separate `git worktree`.
3. **Branch** from the updated `main`: `feat/…`, `fix/…`, `docs/…`, `chore/…`.
4. **Implement**, with tests where logic changes. Check what the user sees in the running app.
5. **Review** the branch diff for bugs and against the spec, and fix what the review confirms.
6. **Simplify:** a quality pass over the diff, with no change in behaviour.
7. **Pull request** against `main`, never against another branch: what changed and why, how it was verified, what wasn't checked, and any breaking change; `Closes #n` when there is an issue. The checks must be green; a red one is fixed, not bypassed.
8. **Merging is the maintainer's call.** After it, check that the commit is in `main`, delete the branch, and set the ticket to `done`.

Pull requests of Dependabot need no ticket. They are merged by the maintainer once the checks are green; one that needs changes in the code gets a ticket first.

A milestone closes when the maintainer has walked its scenario in a real build, not when the tests pass. A change of concept stops new tasks and goes back to the spec.

## Board

The tickets are in the maintainer's Obsidian vault, in Ukrainian: `C:\Workspace\Library\Obsidian\myVault\40 Проєкти\MediaHub\Board`. The rules of that folder are in the `AGENTS.md` beside it. Without access to the vault, say in the pull request which ticket it needs.

## Commands

```
npm install
npm run dev          # the app with the page on port 1422
npm run typecheck    # types of the page
npm test             # vitest, then cargo test
npm run build:web    # types and the page
npm run build        # the page and target/release/mediadesk.exe
npm run clean        # removes apps/mediadesk/dist and target
cargo clippy --workspace --all-targets
```

- `npm run clean` keeps `node_modules` and `.dev-data`, where an app started from `target` has its settings. An exe copied elsewhere keeps them beside itself.
- For a build on Windows on ARM64, see `.cargo/config.toml`.
- CI runs on every pull request: types, both test suites, clippy, a build of the app, `clean` with a new build of the page, and an audit of the dependencies.

## Versions and releases

- The version is set only in `Cargo.toml` at the root; the crates take it from there, and `mediadesk --version` shows it.
- To release:
  1. Bump the version on a branch when the last release has it already (`Cargo.lock` records it too), and wait for the maintainer to merge the pull request.
  2. Run *Release* (`release.yml`) by hand on `main`: it keeps both executables as an artifact and publishes nothing. Try the one for this computer on made-up files; the tests don't see the window, `--help` in a console, or the tools on real programs.
  3. When the maintainer says so, tag `main` with `vX.Y.Z` and push the tag.
  4. *Release* checks that the tag matches the version, tests, and publishes `mediadesk-x64.exe` and `mediadesk-arm64.exe` to a GitHub Release. Compare the files with their checksums there.
- Tags are cut from `main` only, after the merge.
