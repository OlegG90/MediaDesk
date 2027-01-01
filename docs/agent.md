# Agent — how it works (M-06)

A design from a check of Pi Coding Agent 1.10.0 and the maintainer's decisions, both on 2026-12-18. All of it is built (see the order of work). The agent proposes, the user confirms, the app writes.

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

The check above used one-shot `pi -p`. RPC mode, which Media Desk uses, was tried the same day with the same model:

| Question | Result |
|---|---|
| Do the extension's tools work? | Yes: the selection, a lookup and a proposal for three files took 6 s |
| Does `set_model` change Pi's own settings? | No, it holds for that run only |
| A model that fails | `message_end` with `stopReason: "error"` and the provider's message; `agent_settled` still comes |
| Stop, a new chat, the end | `abort` and `new_session` work; Pi ends when its stdin closes |

Not checked: real libraries, messy names in bulk, tags, other providers.

## Decisions (2026-12-18)

- **Media Desk is a front-end for Pi, like Pi-Desktop.** A chat panel, not a one-shot call. Pi is set up the way it is now, interactively in its terminal; Media Desk stores no key for it, remembers only which model was chosen in the panel, and lists the models Pi already has.
- **The panel** is a view of the window's right panel, under a tab of its own. Hiding it, or looking at the details, doesn't end the chat.
- **The agent is utilitarian.** It acts on what is selected: a file or a folder, not the whole virtual library. Usually one item, at most 200 files per request (a downloaded series by seasons). Questions about one item are fine ("find the plot and the cast of this film"); broad questions over all the files are not a goal.
- **What it may change:** names, audio tags, and the place of files: it may propose new folders and moves, such as `Title.(Year)/Season 1/`. It never deletes.
- **Lookups:** Pi gets only the agent's lookup tools (TMDb, TVDB, OMDb, MusicBrainz…). No file tools, no shell. The list of databases is editable in the settings.
- **The web** *(changed on 2026-12-22; it was "no free web" before)*: when the databases have no answer, the agent may search the web, and names the page it found. Names of files may go to the search engine.
- **Undo:** every apply is logged, and "Undo last" reverses it.
- **The cloud warning** (names and relative paths go to the model's provider) is shown once and stays in the settings.
- **Without Pi** a notice at the start says the agent is off, and the panel says how to install it; Media Desk doesn't install it.

## Names

From the vault note "Фільми та Серіали" (Jellyfin/Plex rules, simplified):

| What | Name |
|---|---|
| Film | `Title.(Year).ext` |
| Series folder | `Title.(Year)/Season N/` |
| Episode | `Title.S01E01.[Episode title].ext` |

The same as the FileBot templates `{n}.({y})` and `{n}.{s00e00}.[{t}]`. The templates are a setting; these are the defaults, and the agent is told them in its system prompt.

## Running Pi

One long-lived Pi per Media Desk window, in [RPC mode](https://pi.dev/docs/latest/rpc): JSON lines on stdin and stdout.

```
pi --mode rpc --no-session --no-approve --no-extensions -e <Media Desk's extension>
   --tools 'mediadesk_*' --no-mcp --no-skills --no-prompt-templates
   --no-context-files --no-themes --system-prompt <file>
```

- **Models:** `get_available_models` fills the picker, `set_model` switches. What Pi has configured is what Media Desk shows; the panel opens with the model last chosen in it, or with Pi's default when there is none, or Pi no longer has it or refuses it. Pi's own settings don't change. When Pi fails, its message is shown as it is.
- **Chat:** `prompt` sends a message, the event stream shows the answer as it is written, `abort` is the Stop button.
- **Tools:** `--no-extensions` turns off the user's own Pi extensions; `-e` still loads Media Desk's, and `--tools 'mediadesk_*'` declares only its tools. Built-in `read`, `bash`, `edit` and `write` are not declared.
- **The working folder is `C:\`.** Pi tells the model which folder it runs in, so it must not be one with the user's name.
- Pi is looked for at the path chosen in System > Programs, on `PATH`, then in `~/.pi/agent/bin`. No console window. Closing the window, unless that only hides it in the tray, ends Pi and what it started; a Windows job object sees to it even if Media Desk crashes.

### The agent's tools

A small Pi extension that ships with Media Desk. Its tools don't do the work: each call goes to Media Desk over a local pipe, whose name Pi gets in its environment, and Media Desk answers.

| Tool | What it does |
|---|---|
| `mediadesk_selection` | The selected files: an `id` per file and its path relative to the added folder, its size, and the tags and length of music once the notice about tags or the one about catalogs is accepted; the databases that can be searched, with what each is for; and `webSearch`, whether the web can be |
| `mediadesk_lookup` | A search in one of the databases from the settings: `{database, query, artist?, year?, kind?, season?, language?}` → up to five candidates, and the episodes of the season; `{database, id}` → the plot and the cast of one, or the tracks of an album |
| `mediadesk_web` | `{query}` → up to five pages of the web: title, address and a part of the text (see The web search) |
| `mediadesk_propose` | Hands Media Desk a plan (below). Media Desk checks it and opens the preview; the tool's answer says what passed |
| `mediadesk_catalogs` | The libraries of the connected catalogs, but those of Calibre and of services turned off in System, under Modules: a number, the name, the kind, what each is the main library for, and a few of its files as they are laid out; the templates for new folders |
| `mediadesk_find` | `{query, kind?}` → folders and files in the libraries whose names have all the words, and what a service that knows titles, such as Jellyfin, has by that one; `{library, folder}` → what is in one folder |
| `mediadesk_place` | Hands over places in the libraries (see Places in catalogs) |

Media Desk makes the HTTP requests itself. The databases' API keys are in Windows Credential Manager; neither the extension nor the model sees them. A database is `{name, kind, url}`, its key is kept under its name, and the list can be changed in the settings. The kinds are TVmaze (series, no key), TMDb, OMDb and MusicBrainz (music, no key) *(planned: TVDB)*. MusicBrainz wants at most one request a second: they wait for each other, and one it was too busy for is sent again up to three times.

The ids hold for one selection only, and a new selection never uses the old ones again; Media Desk keeps which file each stands for. Neither keys nor full paths leave the app.

### The web search

A module, `web-search`, in `agent/web.rs`; it is on until it is turned off in System > Modules. While it is off the tool refuses, and the agent is told so with the selection.

- **The databases come first.** The system prompt and the tool's description say so; the app doesn't check it, since only the model knows whether an answer was good enough.
- **Tavily** is asked. Google's Custom Search takes no new customers and ends on 2027-01-01. Brave has a price for each search, with a monthly credit. Tavily answers without an account, by its [keyless access](https://docs.tavily.com/documentation/keyless), as long as it isn't asked often; how often it doesn't say. A free key gives 1,000 searches a month and is entered in System > Agent. It is kept in Windows Credential Manager, and the model doesn't see it.
- **What goes there** is the query alone, at most 300 characters. The prompt asks for the title and the year rather than whole file names.
- **What comes back** is untrusted text, as from the databases. The agent can't open an address: it gets only the part of each page that the search gives, at most 1,500 characters.
- **Addresses in the agent's answers** are links once the answer is complete, and open in the browser. The app opens nothing but `http` and `https` addresses that way.

### The plan

```json
{ "changes": [{ "id": 0, "name": "Condor.S01E01.[What Loneliness].mkv",
                "why": "TVDB: Condor, S01E01" }],
  "skipped": [{ "id": 1, "why": "no title in the name" }] }
```

For music a change can have `tags` (`title`, `artist`, `album`, `track`) instead of, or along with, `name`: those that are to change. An empty text or a track 0 takes the tag out.

### Checking the plan

The plan is untrusted input. The app, not the prompt, guarantees that:

- it is one object of this shape; otherwise `mediadesk_propose` answers with the error and nothing is shown;
- an id that wasn't in the selection, or comes twice, fails the plan; a file the plan leaves out counts as skipped;
- a name is a plain Windows file name: no separators or forbidden characters, no reserved name (`CON`, `NUL`), no dot or space at the end, the same extension;
- a target that is taken, or proposed twice, is shown as a conflict and can't be ticked;
- tags are for files whose tags the app can write, one line each and at most 500 characters; until the user has accepted the notice about tags, or while Edit tags is off in System, under Modules, a plan with tags fails;
- nothing in the plan deletes.

### Preview, apply, undo

1. The first time, the panel says that names and relative paths go to the model's provider. Before tags are first proposed it says that tags go there too.
2. The preview lists old → new, for the name and each tag, and the reason, a tick for each change, and the skipped files. Nothing is ticked that has a conflict.
3. Apply writes the ticked changes only, from the plan the app has kept; the window sends back ids, not names.
4. Right before each write the file's size and time are compared with those at the preview; a file changed since is left alone and reported. For a file whose tags change, its tags are compared instead.
5. Each apply is written to a log, `mediadesk.undo.json`, before the first file is touched: old and new path, folders created, tags before and after, in each kind of tag the file has. The name changes first, then the tags; if the tags can't be written, the file gets its name back. Tags are written into a copy beside the file, which takes its place when it is complete. Without the log nothing is renamed. "Undo last" moves the files back, restores those four tags, leaving what else is in them, and removes the folders it created if they are empty. A file changed since the apply is left alone and reported; one whose disk or share is away can be tried again.
6. The folder is rescanned, and the result says what was done and what wasn't.

## Places in catalogs

Decided on 2026-12-19. "Put into a catalog…" in the menu of a file or a folder asks the agent where in the libraries the files belong. The first time, the panel says that names from the libraries go to the model's provider as well; until that is accepted the three tools refuse.

The agent is told in its system prompt to choose like this:

1. A film, series, artist or album goes where it already is. In two libraries: the main one.
2. What is new goes to the library of its kind that fits by its name: the country first, then the genre, otherwise the main library. A library of mixed kinds is taken only if it is the main one or the user asks for it.
3. New folders are named the way the library's others are; where there is nothing to go by, by the templates in System, under Catalogs.
4. When it isn't sure, it asks.

```json
{ "places": [{ "id": 0, "library": 3, "folder": "Condor (2018)/Season 02", "why": "the series is there already" },
             { "id": 1, "library": 0, "folder": "Sintel (2010)", "already": true, "why": "the same film, smaller" }],
  "skipped": [{ "id": 2, "why": "no artist in the tags" }] }
```

What the app guarantees, whatever the plan says:

- the library is one of those connected, its place here is known, and it is for such files;
- the folder is made of plain Windows names below the library's folder, at most six deep;
- a target that is taken or proposed twice is a conflict and can't be ticked; a file the library has already is shown unticked;
- a place the user chooses instead is a folder inside a library for such files;
- the subtitles and sound tracks named after a video go with it: all of them, or none.

Moving within a share is a rename. To another disk or computer the file is copied under the name `….mediadesk-part`, gets its own name when all of it is there, and only then is the old one deleted, if it hasn't changed. Stop leaves the files already moved at their new places. "Undo last" moves the files back and removes the folders made for them if they are empty; copies, made with "Keep a copy", are not undone.

After a move, also one undone, Jellyfin is told the paths (`/Library/Media/Updated`), and Navidrome starts a quick scan.

## What has to change in the code

Done: `media_core::rename` checks a list of `(file, new name)`, keeps it as a plan and applies the ticked part. It never writes over a file, leaves changed ones alone, and renames the subtitles and sound tracks named after a video. The renames by template use it, and so does the agent, with the undo log. `media_core::placing` does the same for places in libraries, and `media_core::tags` reads and writes the tags, for the agent and for the editing by hand.

## Order of work

1. The shared rename, with the rename by template on top. Done.
2. The agent for **Video names**: the panel, Pi in RPC mode, Media Desk's extension and lookups, the checks, the preview, undo. Done.
3. Places in catalogs, for video and audio. Done.
4. Audio: names and tags. Done.
