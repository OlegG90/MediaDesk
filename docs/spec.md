# Media Desk — Specification

A Windows app for work on media files: video, audio and what lies beside them, in folders on the computer and on the network. It lists them, shows how they are encoded and tagged, renames, copies and deletes them, edits tags, and has an agent that proposes names.

Guiding principles: **no installation step, small size, fast start, offline-first, a limited feature set, modular.** The network is optional; browsing local folders never needs it.

This spec describes the whole product. What isn't built yet is marked *(planned)*; `docs/roadmap.md` has the order, [decisions.md](decisions.md) the reasons, and [CONTEXT.md](../CONTEXT.md) the words.

## Product

| | |
|---|---|
| Display name | Media Desk |
| Executable | `mediadesk.exe` |
| Platforms | Windows 11 (WebView2 is part of the OS) |
| UI language | English only |
| Distribution | one portable executable for x64 and one for ARM64, from GitHub Releases; no installer, not code-signed, no auto-update |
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
- **State** — everything is in `mediadesk.json`: the folders, custom actions, name templates, the apps last used, the theme, the tray, the programs' paths, the agent's settings and the catalogs. The index cache is beside it in `mediadesk-cache`, the snapshots of Calibre libraries in `mediadesk-snapshots`, and the log for undoing the agent's renames and moves in `mediadesk.undo.json`. They are next to the exe when that folder is writable, otherwise in `%APPDATA%\mediadesk`. An exe in the `target` of a checkout keeps them in `.dev-data` at the checkout's root, each build in a folder of its own (`.dev-data/debug`), so that `npm run clean` leaves them.
  - The first start takes over what MediaHub, VDesk and MDesk kept (`mediahub.json`, `vdesk.json`, `mdesk.json`), when their files are where its own would be or in their folders in `%APPDATA%`. Those files stay as they are, so the old apps can still be used; only a `mediahub.json` from the time before VDesk and MDesk is split first, with a copy kept as `mediahub.before-split.json`. If that fails, the app says why and doesn't start, and the next start tries again.
- *(planned)* A network policy.

### Layer 1 — optional modules

`disabledModules` in the settings; a module that is off disappears from the menus and refuses its commands with `"<Label> is turned off in System > Modules"`. All of them are built into the app. System > Modules is the list of them: each has its name, what it does, the files it is for, a switch, and why it can't run now, if so. In the menus it is offered only for those files. There are seven kinds:

- **Edit tags** (`edit-tags`), the changing of tags by hand and by the agent. While it is off, tags are still shown, and the agent proposes only names.
- **Edit book tags** (`edit-book-tags`), the changing of the tags of EPUB and FB2 files by hand. While it is off, they are still shown.
- **Arrange series** (`arrange-series`), the laying out of episodes into folders of their series and seasons; see "Arrange series…" below. While it is off, the item isn't in a folder's menu.
- **Tools** (`tool:…`), operations on a file such as Edit tracks; how they plug in is in [tools.md](tools.md).
- **Checks** (`check:…`), which say what is wrong with a file and what to do about it, such as Check books; see [checks.md](checks.md).
- **Web search** (`web-search`), what the agent falls back on when the databases have no answer. While it is off, the agent has only the databases.
- **Services of catalogs** (`catalog:…`), Jellyfin, Navidrome and Calibre; see [Catalogs](#catalogs). While one is off, it can't be added, nothing asks it, and the agent doesn't see its libraries. Its catalogs stay on the list with their addresses, folders and keys for when it is on again.

## The window

The look is WinUI 3. The window has three parts: the navigation on the left, the content, and a panel on the right. The bar at the top turns the left and the right one on and off, each by itself; the content takes the room they leave. Their widths are changed by dragging their edges. Which are on and how wide they are is remembered. In a window too narrow for all three the right panel covers a part of the content.

The right panel has two views, one at a time, with their tabs in the bar: **Details** of the file chosen in Media, and **Agent**. A click on a file changes what Details shows and neither opens the panel nor switches its tab; "Details", "Edit tags", "Ask the agent…" and "Put into a catalog…" in the menus do, and so does a file opened from Explorer. The app starts with Details, so that Pi runs only once the agent is opened. The layout is part of the core: it is the frame of the whole app. A new view is one more entry in `main.ts`.

The navigation has two items: **Media**, which unfolds into the added folders, and **System**, which unfolds into the panels of settings: General (theme, tray, startup), File names, Catalogs (what keeps media in libraries), Actions, Programs, Agent (the databases and the web search), and Modules.

**The look.** The bar at the top is one colour across the window; under it the navigation has a colour of its own, a shade darker than the bar. Each kind of file has its colour wherever its icon is: video blue, audio pink, subtitles teal, books brown, network folders purple; the items of the navigation with those icons, Media and Catalogs, take them too. Folders in the list have Windows' own folder icon. The theme follows Windows until Light or Dark is chosen in System > General; the choice changes the title bar too. All of this is core: it is the look of the whole app.

## Media

- **The page** starts with the added folders, local or network; they are added and removed here, and removing one leaves its files alone. A search here looks in all of them, by name, folder, and the title, artist and album in a sound file's tags.
- **Add network folder** takes an address such as `\\computer\folder` and a name of the user's own. One that can't be opened isn't added. When the folder refuses who asks, Windows shows its own dialog for a name and password, and keeps them if the user lets it; Media Desk never gets them. **Sign in** does the same for an added folder that refuses later.
- **An open folder** shows its subfolders and files: rows or icons with the extension and codec; search, sort by name, folder, date or size, both ways, and a filter by folder, kind (video, audio, subtitles, books), format and video codec. Any other file is listed too; files that aren't media can be hidden.
- **Open with**, as in Windows: the apps registered for the file's extension, the one last chosen first, and Windows' own dialog for another.
- **Details** in the right panel, with every folder the file is in, and a **Tools** button with the tools ([tools.md](tools.md)) and the custom actions. While a source is unavailable its files are dimmed and can't be opened. Going from file to file doesn't make the panel blink: the next file takes the place of the one before in one go, once it is read. When that takes longer than a moment, its name is shown at once, and the names of the fields stay in place without values until they are read.
  - Of a video, via `ffprobe`: the picture (codec with profile and level, resolution, frame rate, bit depth, HDR, bitrate), a line for each sound track and each subtitles (language, codec, channels, bitrate, marks such as Default and Forced), and the container. A track's size is the one the file states, or its bitrate times the length; without either it isn't shown.
  - Of a sound file, via `lofty`: its tags (title, artist, album, track), codec, rate, channels, bitrate and lyrics. A format that `lofty` can't read, such as WMA, is shown by `ffprobe` like a video's tracks.
- **Edit tags**: the title, artist, album, track and lyrics are changed in the details and saved to the file. An emptied field is taken out of the file. What was typed stays until it is saved or cancelled: a click on another file, or another folder, waits for that, and the details say so.
- **Select** ticks several files and folders: with its button, with Ctrl or Shift and a click, or with Ctrl+A; Escape ends it. Without it a click on a folder opens it. A ticked folder goes whole, with what a filter or the settings hide in it, so under a filter only files can be ticked. A bar over the list says how many folders and files there are and their size, the files in the folders counted too, and copies, moves or deletes them, opens the agent for the videos and music among them and in the folders, or a tool or a check from **Tools** for the files it is for, as does the menu of a ticked row. Only what is shown and can be reached is ticked: what a search, a filter or another folder hides loses its tick, so nothing unseen is moved or deleted. Folders have their own menu as well.
- **A right click** marks what its menu is about, as in Explorer. On a file it chooses the file, as a click does; on a folder it marks the folder without opening it, and Details shows no file. On a ticked row the menu is for all that is ticked; on a row that isn't, the selection ends and the menu is for that row alone. With a menu open, a right click on another row closes it and opens that row's; a click on another row closes it and does what it always does: chooses the file or opens the folder.
- **New folder** makes one in the open folder, or in another from its menu. **Rename folder…** in a folder's menu gives it another name. **Arrange series…** in a folder's menu lays out the episodes in it, and in the folders within it, in place: each series gets a folder named by the template for series of [Catalogs](#catalogs), `{n} ({y})/Season {s}` at first, with its seasons inside. A folder there already for the series or the season is used. A folder named for the series is its own: the seasons are made in it. The episodes of one series are written alike and get its year if one of them says it. The files beside an episode, like its subtitles, go with it, and with "Also rename the episodes" all get names by the template for episodes. The dialog shows each folder as new or there already, with a tick for each episode; videos without an episode number stay where they are, and the dialog says so. Nothing is written over; the move can be undone in the dialog right after it. Folders without files are listed too, but for hidden ones; a search and a filter leave them out.
- **Copy to**, **Move to** and **Delete**, in the menu of a file and of a folder, done by Windows as Explorer does: its progress, its questions about files that are there already, the Recycle Bin. Copy to and Move to offer the other added folders, into which the files go at once, and "Another folder…", which asks for any folder: a subfolder, or one within the same added folder too. A delete asks only where Windows asks: on a network folder, which has no Recycle Bin, Windows warns that it is for good. The folders are rescanned after either. Neither is offered while the folder is offline.
- **Edit tracks…**, in the menu of a video, of a folder and of what is ticked: sound tracks and subtitles are left out, or get another name, language, or the marks Default and Forced. A new file appears beside the original, with nothing re-encoded; with MKVToolNix, names and marks alone are changed in an MKV itself. For several files, those with the same tracks are chosen for once. A strip at the bottom shows the progress, opens to show it file by file, and offers to delete the original of each file that is done, or all of them at the end. How it works is in [tools.md](tools.md).
- **Convert to a smaller file…**, in the same menus: the picture is encoded again in HEVC or H.264, in fewer pixels if you like, and heavy sound is compressed. The dialog says about how big the new file will be; one that isn't smaller isn't kept. HDR videos are left alone for now.
- **Books**: EPUB and FB2 are a kind of file of their own, with an icon, a colour and a place in the filter. A `.fb2.zip` is one too.
  - **Details** show the book's tags: title, authors, series and number in it, language and description, and its format. A module, **Edit book tags**, lets them be changed there as those of music are, with the same rules. The rest of the book stays as it was: it is written to a new file first, which takes the original's place once it is whole and reads back with the new tags. A book with DRM isn't changed. Authors are parted with commas, or with semicolons when a name has a comma. A series is written as Calibre does, and in an EPUB 3 also as the format has it.
  - **Check…**, in the menu of a book, of a folder and of what is ticked, looks for what is wrong with books and offers what can be done: repair it in a new file, or edit the tags. How it works is in [checks.md](checks.md).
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

- A chat in the right panel over the installed **Pi Coding Agent** in RPC mode. Media Desk lists the models Pi has and remembers the one chosen; until then it is Pi's default.
- Acts on the file or folder chosen with "Ask the agent…" in Media's menus (up to 200): names for videos, names and tags for music, and places in the catalogs. It never deletes.
- Pi has only the agent's tools, which Media Desk gives it: the selection, lookups in the databases from the settings (TVmaze, TMDb, OMDb, MusicBrainz; *planned:* TVDB), a search of the web, and handing over a plan. No file tools, no shell.
- **Web search**: when the databases have no answer, the agent searches the web with Tavily and gives the address of the page it used, as a link. It works without a key for a few searches; a free key is entered in System > Agent.
- **Music**: **Propose names and tags** has the agent compare the title, artist, album and track number with the file's name, its folder and MusicBrainz, and propose what is missing or wrong, with a name by the template. The first time the panel says that tags go to the model's provider too. Covers and lyrics are left alone.
- **Safety contract**: the agent hands over a JSON plan and **never writes files itself** — the app checks it, shows a `preview` (old → new, for names and for each tag) → the user ticks → the app applies through the same code as ordinary operations, logs it, and can undo the last apply.
- The call, the JSON and the checks are in [agent.md](agent.md).

## Custom actions

Kept in System > Actions: `{id, name, command, args, kinds?}`, where `args` is one string with placeholders — `%f` the full path, `%d` its folder, `%p` the folder's name, `%n` the name without the extension, `%e` the extension, `%b` the file name — split into arguments at double quotes. An action runs over one file, from the file's menu, as a separate process that the app doesn't wait for. `kinds` are the kinds of files whose menu it is in: video, audio, subtitles, book, other. They are ticked when it is added; without any, as in the actions made before, it is there for every file. Covers "call FileBot", "open in player X", arbitrary scripts.

*(planned)* Several files at once, a confirmation before running, and the agent as one such backend.

## Catalogs

They are a panel of System. A catalog is what keeps media in libraries: a service on a server, **Jellyfin** (films, series, music) or **Navidrome** (music), or **Calibre** (books), which does it in a folder. What is said here is about the two on a server; Calibre, whose library is checked and whose files can be put right, is in [calibre.md](calibre.md). A service is where the app learns which libraries there are, what each is for, where their folders are, and, through the agent, where a file belongs.

- **Add catalog** takes the service's address and what it needs to tell where its folders are: an API key of Jellyfin, or the name and password of an administrator of Navidrome, 0.58 or newer. They are kept in Windows Credential Manager, go only to that address, also when it redirects, and neither the window nor the agent's model gets them back. Over plain http the dialog says that they go unencrypted.
- **Each library** shows its name, kind, how much it has, and each of its folders twice: as the server has it, such as `/media/films`, and as this computer sees it, such as `\\nas\media\films`. Libraries of books, photos and the like are left out.
- **Where a folder is here** is looked for once, when the catalog is added or has a new folder: beside the folders already known, then in the shares of the server's computer, when that is on the local network. A computer that only the service names isn't tried without asking. It is taken by itself only when files that the service names are in it. Otherwise the user shows where it is; a folder without any of those files is refused, and where the service shows no files it is taken as it is.
- The libraries are read again when the page is opened, and with **Refresh**. A service that can't be reached keeps what was read last.
- **Main libraries**: where a kind of file has more than one library, one of them is for what is new, such as an artist that no library has yet. Until it is chosen it is the first of a catalog that has only music, such as Navidrome, for music, else the first of all.
- **Each service is a module** in a file of its own in the app's `catalogs`. It describes itself (its id, name, usual port, how one signs in, a line of help), checks what the user entered, and signs in for a connection that lists libraries, names files in a folder, looks for titles if the service can, and has it look again. The rest of the app, the window included, uses only that. Another service, such as Plex, needs such a file and an entry in `service::ALL`.
- **Remove** takes the catalog off the list with its key or password, and changes nothing in the service.
- **Put into a catalog…**, in the menu of a file or a folder in Media, has the agent tell a film from an episode or a track and find its library and the folder of its series, season, artist or album, or propose new ones. A window shows the places, with the new folders marked; each can be changed, and nothing is moved before the user says so. The files are moved with their subtitles and sound tracks, or copied with **Keep a copy**; the service is asked to look there again, and the move can be undone. How it works is in [agent.md](agent.md).
- **New folders** are named the way the library's others are. Where there is nothing to follow, the templates on this page are used, at first `{n} ({y})` for films, `{n} ({y})/Season {s}` for series and `{artist}/{album}` for music.

## Programs

Four programs aren't a part of the app: ffprobe (the details and codecs of videos), ffmpeg (editing tracks, converting), mkvpropedit of MKVToolNix (naming tracks of an MKV in the file itself; optional) and Pi Coding Agent (the agent).

- Each is looked for at the start: at the path chosen in the settings, on `PATH`, beside the app, then in the folders it is usually in. A chosen file's name must start with the program's, as in `ffprobe-arm64.exe`.
- A notice at the top of the window names what is missing and what is off without it, but for the optional one. Once closed, it returns only when something else is missing too.
- System > **Programs** shows where each was found, and has a button to choose its file.

## Tray / autostart

`tauri-plugin-autostart` + tray (as in Book Reader: close hides to the tray, Quit in the menu). Toggles in System > General.

The app runs once: a second start brings the first one's window to the front, and a start with `--quit` closes it.

## Command line

`mediadesk.exe` takes:

- `<file>` — shows the file in Media: its folder opens and its details are shown. A second start hands the file to the running app. A file newer than the last scan is found too, by scanning its folder again. A file in none of the added folders gets a notice with a button that adds its folder; a hidden file that the list leaves out, or one in a folder that doesn't answer, gets a notice that says so.
- `--print-library [--json]` — prints the virtual library as last scanned, also while the app runs. As text it is the path of every video and sound file, one per line. As JSON it is `{folders: [{path, state, reason}], files: [{path, kind, codec, size, modified, available}]}`; `kind` is `video`, `audio`, `subtitles`, `book` or `other`, `modified` is in ms since the Unix epoch, and `available` is false for the files of a folder that was offline at the last scan.
- `--quit`, `--help` and `--version`.

The release exe has no console of its own: it prints into the console it was started from, or into a pipe or a file. Started from Explorer or a shortcut, it shows the text in a message box instead. Bad arguments end with code 2, and a missing file, or settings that can't be read, with code 1; PowerShell and cmd wait for the exit code only when the output is redirected.

An app that is closed while it writes tags or renames files finishes that first, out of sight. While a tool makes new files it asks whether to stop.

## Repository and build

A Cargo workspace and one npm package:

- `crates/media-core` — the core without Tauri: kinds of files, sources, scanning, settings, actions, names and renames, `--print-library`'s listing.
- `apps/mediadesk` — the app: the window, the tray, the commands, the agent, the command line; its pages are in `ui`.

`npm run dev` starts it; `npm run build` builds the page and the release executable; `npm run clean` removes what they built; `npm test` runs vitest and `cargo test`. `npm run typecheck` checks the page's types. CI runs the checks and builds the app on every pull request. A tag `vX.Y.Z` publishes a release with both executables. Building for Windows on ARM64 needs LLVM's clang (see `.cargo/config.toml`).

## Out of scope (first version)

- Reading books, and a library of them: Book Reader is an app of its own. Media Desk works on the files.
- Converting HDR videos ([tools.md](tools.md)).
- Playing from Jellyfin and Navidrome, and syncing their libraries.
