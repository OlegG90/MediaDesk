# Media Desk — Roadmap

## Stages

On 2026-12-19 the idea changed: MediaHub, an umbrella over media apps, became **Media Desk**, an app of its own for work on media files. Its base is what the Video section did. `zero_version_app` marks the code before that. The steps:

1. Books go: Book Reader is for something else and stays an app of its own. Done.
2. One app: the new name, one executable instead of three, one page **Media** for video and audio, all the settings in System, a name template for audio. Done.
3. The templates' own fields in the rename dialog, sample names in System, a search that looks in tags too. Done.
4. Catalogs: Jellyfin and Navidrome, with their libraries and where the folders of those are on the network. Network folders in Media, with Windows' sign-in. Done.
5. The agent puts files into a catalog: it finds the library and the folder, or proposes new ones, and the app moves them. Done.
6. The agent works on every file in Media: audio names and tags, with MusicBrainz. Done.
7. Removing sound tracks and subtitles from videos, one file or a folder. Done.
8. Names, languages and marks of tracks, in the same dialog. Done.
9. Jellyfin, Navidrome and Edit tags as modules of their own, with switches in System. Done.
10. The agent searches the web when the databases have no answer. Done.
11. Converting videos to smaller files, HDR aside. Done.
12. EPUB and FB2: checking them, with what can be done about what was found ([checks.md](checks.md)), and editing their tags. Done.
13. Calibre libraries as catalogs, and a check of them against their database and an earlier snapshot ([calibre.md](calibre.md)). Done.
14. Fixes for what that check finds, in files only ([calibre.md](calibre.md#fixes)). Done.

## What was built as MediaHub

1. **Shared core (M-01)** — the virtual library as the foundation for Video/Music: sources (local + UNC), a background scanner with timeouts, the index cache, source status (`available`/`unavailable`), file keys (content identity comes with sync), offline resilience (polling + backoff for network folders). Plus the Tauri shell (WinUI3-style) and tray/autostart plumbing.
2. **The Video section (M-02)** — on the core: the file list, ffprobe metadata, playback through system apps, rename by template, custom actions.
3. **The Music section (M-03)** — on the core: tags (`lofty`), tag editing, template rename.
4. **Books (M-04)** — built, and removed on 2026-12-19.
5. **Umbrella (M-05)** — the sections in one window, standalone `vdesk.exe` and `mdesk.exe`, tray/autostart, one app at a time per section, and the standalone apps' command line (`<file>`, `--print-library --json`).
6. **File operations (M-05a)** — copy files and folders between the section's folders, and delete them, through Windows' own copy and delete: its progress, its questions about files that are there already, the Recycle Bin.
7. **Agent (M-06)** — a chat panel over Pi Coding Agent in RPC mode, acting on the selection (the design is in [agent.md](agent.md): MediaHub's lookup tools, the JSON plan → preview → apply → undo contract), after video rename.

Not built: **online catalogs (M-07)**, clients of Jellyfin and Navidrome that play from them. Catalogs became the places files are put into.
