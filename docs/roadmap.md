# MediaHub — Roadmap

## Stages

1. **Shared core (M-01)** — the virtual library as the foundation for Video/Music: sources (local + UNC), a background scanner with timeouts, the index cache, source status (`available`/`unavailable`), content-based file identity, offline resilience (polling + backoff for network folders). Plus the Tauri shell (WinUI3-style) and tray/autostart plumbing.
2. **Video Catalog/Player (M-02)** — on the core: the file list, ffprobe metadata, playback through system apps, custom actions.
3. **Music Catalog/Player (M-03)** — on the core: tags (`lofty`), tag editing, template rename.
4. **Books (M-04)** — detect `breader.exe` + launch (researched: vault note *BookReader-інтеграція*). A `--print-library` CLI can come later for a rich library view.
5. **Umbrella (M-05)** — detect the three apps, one entry point, tray/autostart.
6. **Agent (M-06)** — Pi Coding Agent with the three apps' context (spike: headless invocation, the JSON-plan → preview → apply contract).
7. **Online catalogs (M-07)** — Jellyfin and Navidrome clients (+ current-media offline cache).

## Open questions

- Mobile counterparts for Video/Music — decide when they move to their own repos.
- Full "Open with" enumeration from the registry — possibly as a custom action, not the first version.
- Offline cache bounds for Jellyfin/Navidrome — settle in M-07.
- The exact layer-1 module id list — settle as each milestone lands.
