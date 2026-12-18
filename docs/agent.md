# Agent — how it works (M-06)

A design from a check of Pi Coding Agent 1.10.0 and Олег's decisions, both on 2026-12-18. The names of videos are built; music and moves into folders are not (see the order of work). The agent proposes, the user confirms, the app writes.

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

The check above used one-shot `pi -p`. RPC mode, which MediaHub uses, was tried the same day with the same model:

| Question | Result |
|---|---|
| Do the extension's tools work? | Yes: the selection, a lookup and a proposal for three files took 6 s |
| Does `set_model` change Pi's own settings? | No, it holds for that run only |
| A model that fails | `message_end` with `stopReason: "error"` and the provider's message; `agent_settled` still comes |
| Stop, a new chat, the end | `abort` and `new_session` work; Pi ends when its stdin closes |

Not checked: real libraries, messy names in bulk, tags, other providers.

## Decisions (Олег, 2026-12-18)

- **MediaHub is a front-end for Pi, like Pi-Desktop.** A chat panel, not a one-shot call. Pi is set up the way it is now, interactively in its terminal; MediaHub stores no model and no key for it and lists the models Pi already has.
- **The panel** docks to the right or the bottom of the window; the place is a setting.
- **The agent is utilitarian.** It acts on what is selected: a file or a folder, not the whole library. Usually one item, at most 200 files per request (a downloaded series by seasons). Questions about one item are fine ("find the plot and the cast of this film"); broad questions over the library are not a goal.
- **What it may change:** names, music tags, and the place of files: it may propose new folders and moves, such as `Title.(Year)/Season 1/`. It never deletes.
- **Lookups:** Pi gets only MediaHub's lookup tools (TMDb, TVDB, OMDb, MusicBrainz…). No file tools, no shell, no free web. The list of sources is editable in the settings.
- **Undo:** every apply is logged, and "Undo last" reverses it.
- **The cloud warning** (names and relative paths go to the model's provider) is shown once and stays in the settings.
- **Without Pi** a notice at the start says the agent is off, and the panel says how to install it; MediaHub doesn't install it.
- **Only in MediaHub.** VDesk and MDesk don't have the agent.
- **Books** are read only, for now.

## Names

From the vault note "Фільми та Серіали" (Jellyfin/Plex rules, simplified):

| What | Name |
|---|---|
| Film | `Title.(Year).ext` |
| Series folder | `Title.(Year)/Season N/` |
| Episode | `Title.S01E01.[Episode title].ext` |

The same as the FileBot templates `{n}.({y})` and `{n}.{s00e00}.[{t}]`. The templates are a setting; these are the defaults, and the agent is told them in its system prompt.

## Running Pi

One long-lived Pi per MediaHub window, in [RPC mode](https://pi.dev/docs/latest/rpc): JSON lines on stdin and stdout.

```
pi --mode rpc --no-session --no-approve --no-extensions -e <MediaHub's extension>
   --tools 'mediahub_*' --no-mcp --no-skills --no-prompt-templates
   --no-context-files --no-themes --system-prompt <file>
```

- **Models:** `get_available_models` fills the picker, `set_model` switches. What Pi has configured is what MediaHub shows; the panel opens with Pi's default, and a switch holds until it closes. When Pi fails, its message is shown as it is.
- **Chat:** `prompt` sends a message, the event stream shows the answer as it is written, `abort` is the Stop button.
- **Tools:** `--no-extensions` turns off the user's own Pi extensions; `-e` still loads MediaHub's, and `--tools 'mediahub_*'` declares only its tools. Built-in `read`, `bash`, `edit` and `write` are not declared.
- **The working folder is `C:\`.** Pi tells the model which folder it runs in, so it must not be one with the user's name.
- Pi is looked for at the path chosen in System > Programs, on `PATH`, then in `~/.pi/agent/bin`. No console window. Closing the panel or the window ends Pi and what it started; a Windows job object sees to it even if MediaHub crashes.

### MediaHub's tools

A small Pi extension that ships with MediaHub. Its tools don't do the work: each call goes to MediaHub over a local pipe, whose name Pi gets in its environment, and MediaHub answers.

| Tool | What it does |
|---|---|
| `mediahub_selection` | The selected files: an `id` per file and its path relative to the added folder *(planned: tags for music)*; and the names of the databases that can be searched |
| `mediahub_lookup` | A search in one of the sources from the settings: `{source, query, year?, kind?, season?, language?}` → up to five candidates, and the episodes of the season; `{source, id}` → the plot and the cast of one |
| `mediahub_propose` | Hands MediaHub a plan (below). MediaHub checks it and opens the preview; the tool's answer says what passed |

MediaHub makes the HTTP requests itself. The sources' API keys are in Windows Credential Manager; neither the extension nor the model sees them. A source is `{name, kind, url}`, its key is kept under its name, and the list can be changed in the settings. The kinds are TVmaze (series, no key), TMDb and OMDb *(planned: TVDB, MusicBrainz)*.

The ids hold for one selection only, and a new selection never uses the old ones again; MediaHub keeps which file each stands for. Neither keys nor full paths leave the app.

### The plan

```json
{ "changes": [{ "id": 0, "folder": "Condor.(2018)/Season 1", "name": "Condor.S01E01.[What Loneliness].mkv",
                "why": "TVDB: Condor, S01E01" }],
  "skipped": [{ "id": 1, "why": "no title in the name" }] }
```

*(planned)* `folder` is optional and relative to the added folder the file is in. For music a change can have `tags` (`title`, `artist`, `album`, `track`) instead of, or along with, `name`.

### Checking the plan

The plan is untrusted input. The app, not the prompt, guarantees that:

- it is one object of this shape; otherwise `mediahub_propose` answers with the error and nothing is shown;
- an id that wasn't in the selection, or comes twice, fails the plan; a file the plan leaves out counts as skipped;
- a name is a plain Windows file name: no separators or forbidden characters, no reserved name (`CON`, `NUL`), no dot or space at the end, the same extension;
- *(planned)* a folder is made of such names, stays inside the added folder (no `..`, no drive), and is never a path to an existing file;
- a target that is taken, or proposed twice, is shown as a conflict and can't be ticked;
- nothing in the plan deletes.

### Preview, apply, undo

1. The first time, the panel says that names and relative paths go to the model's provider.
2. The preview lists old → new (with the folder) and the reason, a tick for each change, and the skipped files. Nothing is ticked that has a conflict.
3. Apply writes the ticked changes only, from the plan the app has kept; the window sends back ids, not names. Folders are created as needed.
4. Right before each write the file's size and time are compared with those at the preview; a file changed since is left alone and reported.
5. Each apply is written to a log, `mediahub.undo.json`, before the first file is touched: old and new path *(planned: tags before and after, folders created)*. Without the log nothing is renamed. "Undo last" moves the files back, restores the tags and removes the folders it created if they are empty. A file changed since the apply is left alone and reported.
6. The folder is rescanned, and the result says what was done and what wasn't.

## What has to change in the code

Done: `media_core::rename` checks a list of `(file, new name)`, keeps it as a plan and applies the ticked part. It never writes over a file, leaves changed ones alone, and renames the subtitles and sound tracks named after a video. Video's and Music's renames by template use it, and so does the agent, with the undo log.

To do:

- The shared rename also moves into a folder inside the same added folder and creates the folders it needs.

## Order of work

1. The shared rename, with Video's rename by template on top. Done.
2. The agent for **Video names**: the panel, Pi in RPC mode, MediaHub's extension and lookups, the checks, the preview, undo. Done.
3. Music: names and tags.
4. Moves into folders, for video and music.

Books are left out of writing: their library is Book Reader's, so a change there needs a command of its own first.

The agent is in MediaHub only; VDesk and MDesk don't have it.
