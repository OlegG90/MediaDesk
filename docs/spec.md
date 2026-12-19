# Media Desk — Specification

A Windows app for work on media files: video, audio and what lies beside them, in folders on the computer and on the network. It lists them, shows how they are encoded and tagged, renames, copies and deletes them, edits tags, and has an agent that proposes names.

Guiding principles: **no installation step, small size, fast start, offline-first, a limited feature set, modular.** The network is optional; browsing local folders never needs it.

This spec describes the whole product. What isn't built yet is marked *(planned)*; `docs/roadmap.md` has the order.

## Product

| | |
|---|---|
| Display name | Media Desk |
| Executable | `mediadesk.exe` |
| Platforms | Windows 11 (WebView2 is part of the OS) |
| UI language | English only |
| Distribution | one portable executable, no installer, not code-signed, no auto-update |
| Audience | Personal tool |
| License | MIT |

It was MediaHub, a window over separate video, music and book apps, until 2026-12-19; `zero_version_app` marks that code.

## Architecture

### Layer 0 — the core (never modular)

- **Virtual library**: a list of **sources** — local and network (UNC) folders. One mechanism for both.
  - **Scanner** — background threads only, with timeouts; never blocks the UI.
  - **Index cache** (`mediadesk-cache/library.json`): file → `{key, path, folder, name, size, mtime, sourceId, kind}`, and what was read from the files: codecs, and the words of the tags. A rescan walks the whole folder but opens only new and changed files.
  - **Source status**: `available` / `unavailable` with a reason. An unreachable network folder keeps its last cache, shows with a mark, and rescans with backoff. Network folders use polling, not `FileSystemWatcher` (unreliable on SMB).
  - **File identity** — each file gets an opaque `key` (`sourceId:relativePath`); the backend resolves keys back to paths, which never leave the core. Content identity (a fingerprint that survives rename/move) arrives with sync.
  - **Codecs and tags** — a background task reads each file's codec, and the words of a sound file's tags for the search, once and keeps them in the index cache until the file's size or time changes. Files in an unavailable source wait until it is back.
  - **Copies** — a file with the same name and size in another source is marked as being there too. The link is only shown: sources are never synced or merged.
- **State** — everything is in `mediadesk.json`: the folders, custom actions, name templates, the apps last used, the tray, the programs' paths and the agent's settings. The index cache is beside it in `mediadesk-cache`, and the log for undoing the agent's renames in `mediadesk.undo.json`. They are next to the exe when that folder is writable, otherwise in `%APPDATA%\mediadesk`.
  - The first start takes over what MediaHub, VDesk and MDesk kept (`mediahub.json`, `vdesk.json`, `mdesk.json`), when their files are beside the exe or in their folders in `%APPDATA%`. Those files stay as they are, so the old apps can still be used; only a `mediahub.json` from the time before VDesk and MDesk is split first, with a copy kept as `mediahub.before-split.json`. If that fails, the app says why and doesn't start, and the next start tries again.
- *(planned)* A network policy.

### Layer 1 — optional modules

`disabledModules` in the settings; a module that is off disappears from the menus and refuses its actions with `"<Label> is turned off in System > Modules"`. The only kind so far is a tool, an operation on a file such as removing tracks; how they plug in is in [tools.md](tools.md). There are none yet.

## The window

The look is WinUI 3. The navigation pane, whose width is changed by dragging its edge, has four items: **Media**, which unfolds into the added folders, **Catalogs**, **Agent**, which opens and closes the agent's panel, and **System**, which unfolds into the panels of settings: General (tray, startup), File names, Actions, Programs, Agent (the place of its panel, the databases), and Modules once there are any.

## Media

- **The page** starts with the added folders, local or network, but not those that Catalogs keeps out of it; they are added and removed here, and removing one leaves its files alone. A search here looks in all of them, by name, folder, and the title, artist and album in a sound file's tags.
- **An open folder** shows its subfolders and files: rows or icons with the extension and codec; search, sort by name, folder, date or size, both ways, and a filter by folder, kind (video, audio, subtitles), format and video codec. Any other file is listed too; files that aren't media can be hidden.
- **Open with**, as in Windows: the apps registered for the file's extension, the one last chosen first, and Windows' own dialog for another.
- **Details** beside the list, with every place the file is in, and a **Tools** button with the tools ([tools.md](tools.md), none yet) and the custom actions. While a source is unavailable its files are dimmed and can't be opened.
  - Of a video, via `ffprobe`: the picture (codec with profile and level, resolution, frame rate, bit depth, HDR, bitrate), a line for each sound track and each subtitles (language, codec, channels, bitrate, marks such as Default and Forced), and the container. A track's size is the one the file states, or its bitrate times the length; without either it isn't shown.
  - Of a sound file, via `lofty`: its tags (title, artist, album, track), codec, rate, channels, bitrate and lyrics. A format that `lofty` can't read, such as WMA, is shown by `ffprobe` like a video's tracks.
- **Edit tags**: the title, artist, album, track and lyrics are changed in the details and saved to the file. An emptied field is taken out of the file.
- **Copy to** and **Delete**, in the menu of a file and of a folder, done by Windows as Explorer does: its progress, its questions about files that are there already, the Recycle Bin. Copy to offers the other added folders, also those kept out of Media, where a subfolder can be picked, and any folder at all, for a copy within the same one too. A delete asks only where Windows asks: on a network folder, which has no Recycle Bin, Windows warns that it is for good. The folders are rescanned after either. Neither is offered while the folder is offline.
- The folders are rescanned at the start and when the window is back in front, at most once a minute.

### Rename

By template, of a file or of all the videos and sound files in a folder, from their menus. System > File names has a template for each group:

| Group | Usual template | Fields |
|---|---|---|
| Films | `{n}.({y})` | `{n}` title, `{y}` year |
| Episodes | `{n}.{s00e00}.[{t}]` | the same, `{s00e00}` episode number, `{t}` episode name |
| Audio | `{artist} - {title}` | `{artist}`, `{title}`, `{album}`, `{track}` from the tags |

- The dialog has a field with the template of each group among the files. What is typed there holds for this rename only, and an empty field stands for the template in the settings; a template for good is changed in System > File names, which shows a made-up file's name by each.
- A video's title, year, episode number and episode name come from its present name, and what it lacks from its folders; a title or year typed in the dialog goes to all the videos. Nothing is looked up online.
- A preview lists old → new with a tick for each, and what can't be named and why, such as a missing tag. Only the ticked ones are renamed.
- A file is never written over: a name that is taken, or that two files would get, can't be ticked, and one taken in the meantime is left alone and reported. So is a file that changed since the preview.
- Separate sound tracks and subtitles that carry the video's name are renamed with it, all or none.

## Agent

- A chat panel (right or bottom, a setting) over the installed **Pi Coding Agent** in RPC mode. Media Desk lists the models Pi has and remembers the one chosen; until then it is Pi's default.
- Acts on the file or folder chosen with "Ask the agent…" in Media's menus (up to 200 videos): names for now; audio names and tags and moves into folders are *planned*. It never deletes.
- Pi has only Media Desk's tools: the selection, lookups in the databases from the settings (TVmaze, TMDb, OMDb; *planned:* TVDB, MusicBrainz), and handing over a plan. No file tools, no shell.
- **Safety contract**: the agent hands over a JSON plan and **never writes files itself** — the app checks it, shows a `preview` (old → new) → the user ticks → the app applies through the same code as ordinary operations, logs it, and can undo the last apply.
- The call, the JSON and the checks are in [agent.md](agent.md).

## Custom actions

Kept in System > Actions: `{id, name, command, args}`, where `args` is one string with placeholders — `%f` the full path, `%d` its folder, `%p` the folder's name, `%n` the name without the extension, `%e` the extension, `%b` the file name — split into arguments at double quotes. An action runs over one file, from the file's menu, as a separate process that the app doesn't wait for. Covers "call FileBot", "open in player X", arbitrary scripts.

*(planned)* Several files at once, a confirmation before running, and the agent as one such backend.

## Catalogs

The network folders where media files are kept, by UNC path or on a mapped drive. They are the same folders as in Media: one added there is here too.

- **Each folder** shows its name, path, whether it can be reached and how much room is left, a tick for **Show in Media**, and Remove, which leaves its files alone. One that isn't shown in Media is only tried, its files aren't listed, but files can be copied to it. Adding such a folder in Media shows it there again.
- **Add network folder** takes an address such as `\\computer\folder`, a name of the user's own, and whether Media shows it. A folder that can't be opened isn't added.
- **Sign in** is offered when the folder refuses who asks, and comes by itself while one is added. Windows shows its own dialog and keeps the password if the user lets it; Media Desk never gets it.

### Online catalogs *(planned)*

- Online catalogs, by default configured for **online access** (browse/stream without downloading locally).
- **Jellyfin** (video) and **Navidrome** (music) — dedicated clients: browse libraries/catalogs, play; **cache the current media for offline** (not a full library sync).

## Programs

Two programs aren't a part of the app: ffprobe (the details and codecs of videos) and Pi Coding Agent (the agent).

- Each is looked for at the start: at the path chosen in the settings, on `PATH`, beside the app, then in the folders it is usually in. A chosen file's name must start with the program's, as in `ffprobe-arm64.exe`.
- A notice at the top of the window names what is missing and what is off without it. Once closed, it returns only when something else is missing too.
- System > **Programs** shows where each was found, and has a button to choose its file.

## Tray / autostart

`tauri-plugin-autostart` + tray (as in Book Reader: close hides to the tray, Quit in the menu). Toggles in System > General.

The app runs once: a second start brings the first one's window to the front, and a start with `--quit` closes it.

## Command line

`mediadesk.exe` takes:

- `<file>` — shows the file in Media: its folder opens and its details are shown. A second start hands the file to the running app. A file newer than the last scan is found too, by scanning its folder again. A file in none of the added folders gets a notice with a button that adds its folder; a hidden file that the list leaves out, or one in a folder that doesn't answer, gets a notice that says so.
- `--print-library [--json]` — prints the library as last scanned, also while the app runs. As text it is the path of every video and sound file, one per line. As JSON it is `{folders: [{path, state, reason}], files: [{path, kind, codec, size, modified, available}]}`; `kind` is `video`, `audio`, `subtitles` or `other`, `modified` is in ms since the Unix epoch, and `available` is false for the files of a folder that was offline at the last scan.
- `--quit`, `--help` and `--version`.

The release exe has no console of its own: it prints into the console it was started from, or into a pipe or a file. Started from Explorer or a shortcut, it shows the text in a message box instead. Bad arguments end with code 2, and a missing file, or settings that can't be read, with code 1; PowerShell and cmd wait for the exit code only when the output is redirected.

An app that is closed while it writes tags or renames files finishes that first, out of sight.

## Repository and build

A Cargo workspace and one npm package:

- `crates/media-core` — the library without Tauri: kinds of files, sources, scanning, settings, actions, names and renames, `--print-library`'s listing.
- `apps/mediadesk` — the app: the window, the tray, the commands, the agent, the command line; its pages are in `ui`.

`npm run dev` starts it; `npm run build` builds the page and the release executable; `npm test` runs vitest and `cargo test`. Building for Windows on ARM64 needs LLVM's clang (see `.cargo/config.toml`).

## Out of scope (first version)

- Books: Book Reader is an app of its own.
- Removing tracks and converting; their place is ready ([tools.md](tools.md)).
- Full Jellyfin/Navidrome library sync — only caching the current media.
