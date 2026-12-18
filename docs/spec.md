# MediaHub — Specification

A thin desktop umbrella (Windows) over three standalone media apps — a book reader, a video catalog/player, and a music catalog/player — plus an agent whose context is always bound to those three apps. Each media app can run on its own; MediaHub gives them one window, a shared tray and autostart, and the agent.

Guiding principles: **no installation step on the desktop, small size, fast start, offline-first, a limited feature set, modular (PswManager/BookReader-style layer 0 / layer 1).** The network is optional; browsing local folders never needs it.

This spec describes the whole product. What isn't built yet is marked *(planned)*; `docs/roadmap.md` has the order.

## Product

| | |
|---|---|
| Display name | MediaHub |
| Executables | `mediahub.exe`; `vdesk.exe` (VDesk, Video) and `mdesk.exe` (MDesk, Music) |
| Platforms | Windows 11 (WebView2 is part of the OS) |
| UI language | English only |
| Distribution | portable executables, each usable alone, no installer, not code-signed, no auto-update |
| Audience | Personal tool |
| License | MIT |

## The umbrella and its apps

Each section is a module: a Tauri plugin and a UI package. Two kinds of shell host it: MediaHub, which puts the sections in one window with one tray icon, and the section's own app, which gives it the whole window. MediaHub runs the sections in its own process; it never embeds another app's window. The apps:

- **Book Reader** (`breader.exe`) — books. An app of its own (desktop + Android) in its own repository, `book-reader`, which gives MediaHub its Tauri plugin (`plugin-books`) and its page. Reading, the library, catalogs and sync are all its code; MediaHub runs them in its own process. See the vault note *BookReader-інтеграція*.
- **Video Catalog/Player** (`vdesk.exe`) — video. A standalone app on the shared core: a library of attached folders, ffprobe metadata, playback through system apps, rename, custom actions.
- **Music Catalog/Player** (`mdesk.exe`) — music. A standalone app on the shared core: a library, tags and encoding (`lofty`), tag editing, template rename, custom actions.
- **Agent** — a component of the umbrella, not a standalone app: a chat panel over Pi Coding Agent that works on the selected file or folder and proposes names, tags and moves for the user to confirm.

The shared core lives in this repository for now; after the Video/Music vision is realized, those apps move to their own repositories (like Book Reader) and the core becomes a shared package (like reader-core).

## Architecture

### Layer 0 — the core (never modular)

- **Virtual library**: each section (`video` / `music`) holds a list of **sources** — local and network (UNC) folders. One mechanism for both. Books are in Book Reader's own library.
  - **Scanner** — background threads only, with timeouts; never blocks the UI.
  - **Index cache** (like `breader-cache/library.json`): file → `{key, path, folder, name, size, mtime, sourceId, kind}`, and the codecs. A rescan walks the whole folder but opens only new and changed files.
  - **Source status**: `available` / `unavailable` with a reason. An unreachable network folder keeps its last cache, shows with a mark, and rescans with backoff. Network folders use polling, not `FileSystemWatcher` (unreliable on SMB).
  - **File identity** — each file gets an opaque `key` (`sourceId:relativePath`); the backend resolves keys back to paths, which never leave the core. Content identity (a fingerprint that survives rename/move) arrives with sync.
  - **Codecs** — a background task per section reads each file's codec once and keeps it in the index cache until the file's size or time changes. Files in an unavailable source wait until it is back.
  - **Copies** — a file with the same name and size in another source is marked as being there too. The link is only shown: sources are never synced or merged.
- **State** — each section keeps its own: folders, custom actions and the apps last used in `vdesk.json` (Video) and `mdesk.json` (Music), with the index cache beside it in `vdesk-cache` / `mdesk-cache`. `mediahub.json` holds only the umbrella's settings, such as the tray and the paths to Pi and Book Reader. Each file is next to the exe when that folder is writable, otherwise in `%APPDATA%\<name>`. So MediaHub and a standalone app share a library when their executables are in one folder, or both in folders that aren't writable.
  - An older `mediahub.json`, which held everything, is split by whichever app starts first. A copy stays as `mediahub.before-split.json`; the folders and actions of books are not carried over. If the split fails, the app says why and doesn't start.
- *(planned)* Settings merged across windows; a network policy.

### Layer 1 — optional modules *(planned)*

The PswManager/Book Reader module pattern: `disabledModules` in settings; a disabled module disappears from the UI and refuses its actions with `"<Label> is turned off in System > Modules"` (never a broken button). Planned ids (settled per milestone):

- `capability:video`, `capability:music`, `capability:books` — the app integrations (hide the section).
- `capability:agent` — the AI agent.
- `capability:catalogs` — online catalogs (Jellyfin, Navidrome clients).
- `capability:custom-actions` — the custom-actions engine.
- `tool:…` — operations on a file, such as removing tracks; how they plug in is in [tools.md](tools.md).
- Inside Video/Music: formats and operations (metadata, rename) as their own modules.

## Sections

Video and Music show their files the same way; the layout follows Book Reader's, the look is WinUI 3.

- **Navigation pane**: foldable groups, a width changed by dragging its edge. Video and Music have three pages each: its files, its catalogs (Jellyfin, Plex and the like) and its settings. MediaHub's own settings are the last item, **System**.
- **Files page**: the section's folders, local or network, where they are added and removed; removing one leaves its files alone. A search here looks in all of them.
- **An open folder** shows its subfolders and files: rows or icons with the extension and codec; search, a filter by format and codec, sort by name, folder, date or size, both ways.
- **What lies beside the media** is listed too: in Video, separate sound tracks and subtitles, and any other file, as in Music. Files that aren't media can be hidden.
- **Open with**, as in Windows: the apps registered for the file's extension, the one last chosen first, and Windows' own dialog for another.
- **Details** beside the list, with every place the file is in, and a **Tools** button with what can be done to the file: the section's tools ([tools.md](tools.md), none yet) and its custom actions. While a source is unavailable its files are dimmed and can't be opened.
- **Copy to** and **Delete**, in the menu of a file and of a folder, done by Windows as Explorer does: its progress, its questions about files that are there already, the Recycle Bin. Copy to offers the section's other folders, where a subfolder can be picked, and any folder at all, for a copy within the same one too. A delete asks only where Windows asks: on a network folder, which has no Recycle Bin, Windows warns that it is for good. The folders are rescanned after either. Neither is offered while the folder is offline.
- **Books** shows Book Reader's library in MediaHub's window: its pages (Continue reading, Books, Series, Removed when there is a cloud, Catalogs, Settings) are in the navigation pane, and it takes MediaHub's colours and font. A book opens in a window of its own, and stays open when MediaHub's window is closed.
  - It is opened on the first visit. Its library, settings and reading positions are those of the `breader.exe` found beside MediaHub or at the path set in System; without one, those kept in `%APPDATA%\book-reader`.
  - The page is Book Reader's own, built by `scripts/books-page.mjs` from the `book-reader` package and shown in a frame. The two talk through the package's `host` module. The books' windows can't call MediaHub's own commands.
- The folders are rescanned at the start and when the window is back in front, at most once a minute.

## Video Catalog/Player

- Lists files from its sources (see Sections).
- **Metadata** via `ffprobe` (JSON), in the details: the picture (codec with profile and level, resolution, frame rate, bit depth, HDR, bitrate), a line for each sound track and each subtitles (language, codec, channels, bitrate, marks such as Default and Forced), and the container. A track's size is the one the file states, or its bitrate times the length; without either it isn't shown.
- **Playback** through system apps: "Open with the default app" (`ShellExecute`) or another registered one (see Open with).
- **Rename** by template, of a file or of all the videos in a folder, from their menus. One template is for films, `{n}.({y})`, and one for episodes, `{n}.{s00e00}.[{t}]`; both can be changed in Video's settings. The title, year, episode number and episode name come from the file's present name, and what it lacks from its folders; a title or year typed in the dialog goes to all the files. Nothing is looked up online.
  - A preview lists old → new with a tick for each, and what can't be named and why. Only the ticked ones are renamed.
  - A file is never written over: a name that is taken, or that two files would get, can't be ticked, and one taken in the meantime is left alone and reported. So is a file that changed since the preview.
  - Separate sound tracks and subtitles that carry the video's name are renamed with it, all or none.
- Custom actions apply (see below).

## Music Catalog/Player

- Lists files from its sources.
- **Metadata**: tags and encoding (codec, bitrate, rate) via `lofty`.
- **Tag editing** natively (artist, lyrics, …).
- **Rename** by template from the tags, natively, with preview/confirm, under the same rules as Video.
- Custom actions apply.

## Agent

- A chat panel in MediaHub (right or bottom, a setting) over the installed **Pi Coding Agent** in RPC mode. The model is Pi's own setting; MediaHub lists the models Pi has. Not in VDesk or MDesk.
- Acts on the file or folder chosen with "Ask the agent…" in Video's menus (up to 200 files): names for now; music tags and moves into folders are *planned*. It never deletes; Books are read only.
- Pi has only MediaHub's tools: the selection, lookups in the databases from the settings (TVmaze, TMDb, OMDb; *planned:* TVDB, MusicBrainz), and handing over a plan. No file tools, no shell.
- **Safety contract**: the agent hands over a JSON plan and **never writes files itself** — the app checks it, shows a `preview` (old → new) → the user ticks → the app applies through the same code as ordinary operations, logs it, and can undo the last apply.
- The call, the JSON and the checks are in [agent.md](agent.md).

## Custom actions

Each section keeps its own, in its settings: `{id, name, command, args}`, where `args` is one string with placeholders — `%f` the full path, `%d` its folder, `%p` the folder's name, `%n` the name without the extension, `%e` the extension, `%b` the file name — split into arguments at double quotes. An action runs over one file, from the file's menu, as a separate process that the app doesn't wait for. Covers "call FileBot", "open in player X", arbitrary scripts.

*(planned)* Several files at once, a confirmation before running, and the agent as one such backend.

## Online catalogs *(planned)*

The Catalogs page of each section is there, empty.

- By default configured for **online access** (browse/stream without downloading locally).
- **Jellyfin** (video) and **Navidrome** (music) — dedicated clients: browse libraries/catalogs, play; **cache the current media for offline** (not a full library sync).

## Programs

The apps run programs that aren't a part of them: ffprobe (Video), Pi Coding Agent (the agent) and `breader.exe` (the library in Books). Music needs none, and none of them needs bash.

- Each is looked for at the start: at the path chosen in the settings, on `PATH`, beside the app, then in the folders it is usually in. A chosen file's name must start with the program's, as in `ffprobe-arm64.exe`.
- A notice at the top of the window names what is missing and what is off without it. Once closed, it returns only when something else is missing too. Without Book Reader nothing is off, so there is no notice.
- **Programs** in the settings (System in MediaHub, Settings in VDesk) shows where each was found, and has a button to choose its file. ffprobe's path is in `vdesk.json`, so VDesk and MediaHub share it.

## Tray / autostart

`tauri-plugin-autostart` + tray (as in Book Reader: close hides to the tray, Quit in the menu). Toggles in MediaHub's System page. VDesk and MDesk have a tray setting of their own and no autostart.

Each app runs once: a second start brings the first one's window to the front, and a start with `--quit` closes it.

## Command line

VDesk and MDesk take:

- `<file>` — shows the file on the library page: its folder opens and its details are shown. A second start hands the file to the running app. A file newer than the last scan is found too, by scanning its folder again. A file in none of the section's folders gets a notice with a button that adds its folder; a hidden file that the list leaves out, or one in a folder that doesn't answer, gets a notice that says so.
- `--print-library [--json]` — prints the library as last scanned, also while another app has the section. As text it is the path of every media file, one per line. As JSON it is `{folders: [{path, state, reason}], files: [{path, kind, codec, size, modified, available}]}`; `kind` is `media`, `audio`, `subtitles` or `other`, `modified` is in ms since the Unix epoch, and `available` is false for the files of a folder that was offline at the last scan.
- `--quit`, `--help` and `--version`.

The release exe has no console of its own: it prints into the console it was started from, or into a pipe or a file. Started from Explorer or a shortcut, it shows the text in a message box instead. Bad arguments end with code 2, and a missing file or library with code 1; PowerShell and cmd wait for the exit code only when the output is redirected.

## One app at a time

One app at a time has a section's files: it keeps `vdesk.lock` or `mdesk.lock` beside them open, with its own name and path inside, and Windows lets go of it when the app ends, also after a crash. While another app has a section, its pages say which one, with a button that closes that app and opens the section here. It also opens by itself when the window comes to the front after that app was closed. The same goes for MediaHub and for the standalone apps.

Books works the same way with `breader.lock`, which Book Reader keeps beside its settings. Book Reader started while MediaHub has the library asks whether to close MediaHub. A Book Reader from before the lock doesn't know it and must not run beside MediaHub's Books.

An app that is closed while it writes tags or renames files finishes that first, out of sight.

## Repository and build

One repository with a Cargo workspace and npm workspaces:

- `crates/media-core` — the library without Tauri: media types, sources, scanning, settings, the lock, actions, `--print-library`'s listing.
- `crates/plugin-video`, `crates/plugin-music` — the sections as Tauri plugins.
- `crates/shell-common` — what every app's shell shares: the window, the tray, the commands over the sections, the command line.
- `ui/shared`, `ui/video`, `ui/music` — the pages; each section package has `mount(container)`.
- `apps/mediahub`, `apps/video`, `apps/music` — the three executables. MediaHub also takes `plugin-books` and the `book-reader` npm package from Book Reader's `mediahub` branch on GitHub, each pinned to one commit; after a merge there, both pins move together. `.npmrc` allows npm's git dependencies.

`npm run dev` (MediaHub), `dev:video`, `dev:music`; `npm run build` builds the pages and the three release executables; `npm test` runs vitest and `cargo test`. Building for Windows on ARM64 needs LLVM's clang (see `.cargo/config.toml`). Google Drive sign-in in Books needs `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` at build time, as in Book Reader.

## Out of scope (first version)

- Embedding another app's window.
- Mobile counterparts for Video/Music (decide when they move to their own repos).
- Full Jellyfin/Navidrome library sync — only caching the current media.
