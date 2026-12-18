# MediaHub — Roadmap

## Stages

On 2026-12-19 the idea changed: MediaHub becomes **Media Desk**, an app of its own for work on media files, no longer an umbrella over others. Its base is what the Video section does. `zero_version_app` marks the code before that. The steps:

1. Books go: Book Reader is for something else and stays an app of its own. Done.
2. One app: the new name, one executable instead of three, one section **Media** for video and audio, all the settings in System.
3. Audio in Media: its tags and encoding in the details, tag editing, templates of its own for names.
4. The agent works on every file in Media: audio names and tags.
5. The agent proposes moves into folders.

The Catalogs page stays: it is where access to network folders and media stores will be set up.

## What is built

1. **Shared core (M-01)** — the virtual library as the foundation for Video/Music: sources (local + UNC), a background scanner with timeouts, the index cache, source status (`available`/`unavailable`), file keys (content identity comes with sync), offline resilience (polling + backoff for network folders). Plus the Tauri shell (WinUI3-style) and tray/autostart plumbing.
2. **Video Catalog/Player (M-02)** — on the core: the file list, ffprobe metadata, playback through system apps, rename by template, custom actions.
3. **Music Catalog/Player (M-03)** — on the core: tags (`lofty`), tag editing, template rename.
4. **Books (M-04)** — built, and removed on 2026-12-19.
5. **Umbrella (M-05)** — the sections in one window, standalone `vdesk.exe` and `mdesk.exe`, tray/autostart, one app at a time per section, and the standalone apps' command line (`<file>`, `--print-library --json`).
6. **File operations (M-05a)** — copy files and folders between the section's folders, and delete them, through Windows' own copy and delete: its progress, its questions about files that are there already, the Recycle Bin.
7. **Agent (M-06)** — a chat panel over Pi Coding Agent in RPC mode, acting on the selection (the design is in [agent.md](agent.md): MediaHub's lookup tools, the JSON plan → preview → apply → undo contract), after video rename.
8. **Online catalogs (M-07)** — Jellyfin and Navidrome clients (+ current-media offline cache).

## Open questions

- Mobile counterparts for Video/Music — decide when they move to their own repos.
- Offline cache bounds for Jellyfin/Navidrome — settle in M-07.
- The exact layer-1 module id list — settle as each milestone lands.
