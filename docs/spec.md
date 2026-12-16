# MediaHub — Specification

A thin desktop umbrella (Windows) over three standalone media apps — a book reader, a video catalog/player, and a music catalog/player — plus an agent whose context is always bound to those three apps. Each media app can run on its own; MediaHub finds them, gives one entry point, a shared tray/autostart, and the agent.

Guiding principles: **no installation step on the desktop, small size, fast start, offline-first, a limited feature set, modular (PswManager/BookReader-style layer 0 / layer 1).** The network is optional; browsing local folders never needs it.

## Product

| | |
|---|---|
| Display name | MediaHub |
| Executable | `mediahub.exe` |
| Platforms | Windows 11 (WebView2 is part of the OS) |
| UI language | English only |
| Distribution | a single portable `mediahub.exe`, no installer, not code-signed, no auto-update |
| Audience | Personal tool |
| License | MIT |

## The umbrella and its apps

MediaHub is a **thin launcher** (detect + spawn; it never embeds another app's window). It discovers three standalone apps and delegates to them:

- **Book Reader** (`breader.exe`) — books. Already exists (desktop + Android). Integration: detect `breader.exe` nearby (own folder → configured path); "Open" launches `breader.exe "<path>"` (its single-instance plugin deep-links). All management, reading, catalogs and sync stay inside Book Reader. See the vault note *BookReader-інтеграція*.
- **Video Catalog/Player** — video. A standalone app on the shared core: a library of attached folders, ffprobe metadata, playback through system apps, rename, custom actions.
- **Music Catalog/Player** — music. A standalone app on the shared core: a library, tags (`lofty`) + ffprobe, tag editing, template rename, custom actions.
- **Agent** — a component of the umbrella, not a standalone app. Its context is always bound to the three apps; it enriches metadata and proposes renames/tag edits across all three.

The shared core lives in this repository for now; after the Video/Music vision is realized, those apps move to their own repositories (like Book Reader) and the core becomes a shared package (like reader-core).

## Architecture

### Layer 0 — the core (never modular)

- **Virtual library**: each media type (`video` / `books` / `music`) holds a list of **sources** — local and network (UNC) folders. One mechanism for all three.
  - **Scanner** — background threads only, with timeouts; never blocks the UI.
  - **Index cache** (like `breader-cache/library.json`): file → `{key, path, name, ext, size, mtime, mediaType, sourceId, cachedMeta}`. A rescan reads only changes.
  - **Source status**: `available` / `unavailable` with a reason. An unreachable network folder keeps its last cache, shows with a mark, and rescans with backoff. Network folders use polling, not `FileSystemWatcher` (unreliable on SMB).
  - **File identity** — each file gets an opaque `key` (`sourceId:relativePath`); the backend resolves keys back to paths, which never leave the core. Content identity (a fingerprint that survives rename/move) arrives with sync.
- Settings merge across windows; the network policy; tray/autostart plumbing.

### Layer 1 — optional modules

The PswManager/Book Reader module pattern: `disabledModules` in settings; a disabled module disappears from the UI and refuses its actions with `"<Label> is turned off in Settings > Modules"` (never a broken button). Planned ids (settled per milestone):

- `capability:video`, `capability:music`, `capability:books` — the app integrations (hide the section).
- `capability:agent` — the AI agent.
- `capability:catalogs` — online catalogs (Jellyfin, Navidrome clients).
- `capability:custom-actions` — the custom-actions engine.
- Inside Video/Music: formats and operations (metadata, rename) as their own modules.

## Video Catalog/Player

- Lists files from its sources; search, sort, filter.
- **Metadata** via `ffprobe` (JSON): container, video/audio codecs, resolution, bitrate, duration, tracks/subtitles.
- **Playback** through system apps: "Open with the default app" (`ShellExecute`) plus a configurable list of players.
- **Rename** by template, natively: `preview → confirm → apply`; never overwrites (a duplicate does not clobber the existing file).
- Custom actions apply (see below).

## Music Catalog/Player

- Lists files from its sources.
- **Metadata**: tags via `lofty` (artist, album, track, lyrics) + `ffprobe` for encoding (codec/bitrate/rate).
- **Tag editing** natively (artist, lyrics, …).
- **Rename** by template, natively, with preview/confirm.
- Custom actions apply.

## Agent

- Invokes the installed **Pi Coding Agent** (headless) with an external model.
- Context bound to the three apps: each app exposes its state through a contract (Book Reader — a `--print-library` CLI; Video/Music — the shared core).
- Tasks: enrich metadata, recognize "title → series/episode", clean tags, propose renames.
- **Safety contract**: the agent returns a JSON plan and **never writes files itself** — the app shows a `preview` (diff of names/tags) → the user confirms → the app applies through the same code as ordinary operations.

## Custom actions

Declarative, config-driven: `{id, name, mediaType, scope (1 / N files), command, args-template with placeholders (%f, %d, %n, %e, %folder…), confirm}`. Run as a separate process, asynchronously. Covers "call FileBot", "open in player X", arbitrary scripts. The agent is one such backend.

## Online catalogs

- By default configured for **online access** (browse/stream without downloading locally).
- **Jellyfin** (video) and **Navidrome** (music) — dedicated clients: browse libraries/catalogs, play; **cache the current media for offline** (not a full library sync).

## Tray / autostart

`tauri-plugin-autostart` + tray (as in Book Reader: close hides to the tray, Quit in the menu). Toggles in Settings. Owned by the umbrella.

## Out of scope (first version)

- Embedding another app's window (thin launcher only).
- Full "Open with" enumeration from the registry (ProgID, 32/64-bit registry, UWP apps) — later, possibly as a custom action.
- Mobile counterparts for Video/Music (decide when they move to their own repos).
- Full Jellyfin/Navidrome library sync — only caching the current media.
