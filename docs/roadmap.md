# MediaHub — Roadmap

## Stages

Done: the core, Video, Music, Books, the umbrella with the standalone apps and their command line, copying and deleting files, and the agent for the names of videos. Next: the agent for music, then moves into folders.

1. **Shared core (M-01)** — the virtual library as the foundation for Video/Music: sources (local + UNC), a background scanner with timeouts, the index cache, source status (`available`/`unavailable`), file keys (content identity comes with sync), offline resilience (polling + backoff for network folders). Plus the Tauri shell (WinUI3-style) and tray/autostart plumbing.
2. **Video Catalog/Player (M-02)** — on the core: the file list, ffprobe metadata, playback through system apps, rename by template, custom actions.
3. **Music Catalog/Player (M-03)** — on the core: tags (`lofty`), tag editing, template rename.
4. **Books (M-04)** — Book Reader's library in MediaHub's window, from Book Reader's own plugin and page; `--quit` and `--print-library --json` in Book Reader.
5. **Umbrella (M-05)** — the sections in one window, standalone `vdesk.exe` and `mdesk.exe`, tray/autostart, one app at a time per section, and the standalone apps' command line (`<file>`, `--print-library --json`).
6. **File operations (M-05a)** — copy files and folders between the section's folders, and delete them, through Windows' own copy and delete: its progress, its questions about files that are there already, the Recycle Bin.
7. **Agent (M-06)** — a chat panel over Pi Coding Agent in RPC mode, acting on the selection (the design is in [agent.md](agent.md): MediaHub's lookup tools, the JSON plan → preview → apply → undo contract), after video rename.
8. **Online catalogs (M-07)** — Jellyfin and Navidrome clients (+ current-media offline cache).

## Open questions

- Mobile counterparts for Video/Music — decide when they move to their own repos.
- Offline cache bounds for Jellyfin/Navidrome — settle in M-07.
- The exact layer-1 module id list — settle as each milestone lands.
