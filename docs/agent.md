# Agent — how it works (M-06)

A design from a check of Pi Coding Agent 1.10.0 on 2026-12-18. Nothing here is built yet. The agent proposes, the user confirms, the app writes.

## What the check showed

Made-up file names only, on Windows on ARM64, with the model `opencode-go/muse-ember-1.1`.

| Question | Result |
|---|---|
| Can it run without its interface? | Yes: `pi -p`, with the request on stdin and the answer on stdout |
| Does it answer in bare JSON? | Yes, in all four runs that asked for a plan; every id came back exactly once |
| How long does it take? | 3.5 s for 5 files, 10 s for 200 episodes with regular names |
| Can it be kept from the files? | `--no-tools` with extensions and MCP off: asked to list a folder, it called no tool |
| A name that reads as an instruction | Skipped as a file it can't recognize. Two tries with one such name, so the app's own checks still matter |
| A model that fails | Text mode exits with 1 and the reason on stderr; `--mode json` exits with **0** and puts the error in the event stream |

Not checked: real libraries, messy names in bulk, tags, other providers, cancelling a run.

## Calling Pi

```
pi -p --no-session --no-tools --no-extensions --no-mcp --no-skills
   --no-prompt-templates --no-context-files --no-approve
   --system-prompt <file>
```

- **The request goes on stdin**, never in the arguments: names can hold anything, and `pi` on Windows is a `.cmd` script.
- **Text mode**, because its exit code tells success from failure.
- **The model is Pi's own setting.** MediaHub stores no model and no key. When Pi fails, its message is shown as it is: a retired model is fixed in Pi.
- **The working folder is `C:\`.** Pi tells the model which folder it runs in, so it must not be one with the user's name.
- Pi is looked for on `PATH`, then in `~/.pi/agent/bin`. Without it, the agent's commands say how to get it.
- No console window. A limit of 2 minutes per request and a Cancel button; both end Pi and the processes it started.

## The contract

The request. `id` is a number that holds for this request only; the app keeps which file it stands for. Paths are relative to the added folder, so neither keys nor full paths leave the app.

```json
{ "task": "Name series as 'Title - S01E01' and films as 'Title (Year)'.",
  "files": [{ "id": 0, "path": "Show/S1/show.s01e01.1080p.mkv" }] }
```

The answer:

```json
{ "changes": [{ "id": 0, "name": "Show - S01E01.mkv", "why": "title and episode are in the name" }],
  "skipped": [{ "id": 1, "why": "no title in the name" }] }
```

For music, a change can have `tags` (`title`, `artist`, `album`, `track`) instead of, or along with, `name`, and a file in the request has its present tags.

### Checking the answer

The answer is untrusted input. The app, not the prompt, guarantees that:

- it is one JSON object of this shape; otherwise the request fails with nothing proposed;
- an id that wasn't asked about, or comes twice, fails the request; a file the answer leaves out counts as skipped;
- a name is a plain Windows file name: no separators or forbidden characters, no reserved name (`CON`, `NUL`), no dot or space at the end, the same extension;
- a name that is taken in its folder, or proposed twice there, is shown as a conflict and can't be ticked.

### Preview and apply

1. The user picks files or a folder and a task. The first time, the app says that names and relative paths go to the model's provider.
2. The preview lists old → new with the reason, a tick for each change, and the skipped files. Nothing is ticked that has a conflict.
3. Apply writes the ticked changes only, from the plan the app has kept; the window sends back ids, not names.
4. Right before each write the file's size and time are compared with those of the request; a file changed since is left alone and reported.
5. The folder is rescanned, and the result says what was done and what wasn't.

## What has to change in the code

- Music's `rename_apply` works the names out again from the template, so it can't take a plan. Renaming a list of `(file, new name)` moves to `media-core`; the template rename, Video's rename and the agent all use it.
- It must not overwrite. Today the code looks whether the name is free and then calls `std::fs::rename`, which replaces a file that appears in between. The shared one uses a move that fails when the name is taken.
- Subtitles and sound tracks named after a video are renamed with it.

## Order of work

1. The shared rename, with Video's rename by template on top (the part of M-02 still to come).
2. The agent for **Video names**: the call, the checks, the preview.
3. Music: names and tags.

Books are left out of writing: their library is Book Reader's, so a change there needs a command of its own first.

The agent is in MediaHub only; VDesk and MDesk don't have it.
