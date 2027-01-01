# Media Desk

An app for work on the media files on your computer: video, audio, subtitles and books, in local and network folders. A personal tool for Windows 11, built with Tauri 2.

`mediadesk.exe` is portable: no installer, and the settings live next to it when its folder is writable, otherwise in `%APPDATA%\mediadesk`.

## Download

`mediadesk-x64.exe`, or `mediadesk-arm64.exe` for Windows on ARM, from [Releases](https://github.com/OlegG90/MediaDesk/releases). The files aren't signed, so Windows may warn at the first start. `ffmpeg` with `ffprobe`, MKVToolNix and Pi are installed apart; the app says what is off without them.

This page describes `main`. What was added since the last release isn't in its files yet.

## Features

**Files**

- Folders, local or on the network, that keep their files listed while offline.
- Subfolders and files as rows or icons with the extension and codec; search, in the tags of music too; filters by kind, format and codec; sorting.
- Details in the right panel: the picture, sound tracks and subtitles of a video (from `ffprobe`), the tags, sound and lyrics of a sound file, the tags of an EPUB or FB2.
- Copy or move to another folder and delete, one file or folder or several, done by Windows as in Explorer; make and rename folders.
- Open with any app registered for the file, and custom actions: commands of your own for the kinds of files you choose.

**Names and tags**

- Renaming by templates for films, episodes and audio, with a preview.
- Arranging the episodes in a folder into folders of their series and seasons.
- Editing the tags of music, EPUB and FB2.

**Tools and checks**, for one file, a folder, or all that is ticked

- Edit tracks: remove sound tracks and subtitles from videos, or change their names, languages and marks, without re-encoding (with `ffmpeg`, and `mkvpropedit` of MKVToolNix if it is there).
- Convert videos to smaller files, with the processor or the graphics chip (with `ffmpeg`). HDR videos are left alone for now.
- Check EPUB and FB2 files: what is wrong, and what can be done about it, such as a repaired copy.

**Catalogs**

- Jellyfin and Navidrome: their libraries, and where the folders of those are on your network. The agent finds the place of a file in them, and the app moves or copies it there once you agree.
- Calibre: a check of a library against its database and an earlier snapshot, for missing, damaged, unknown and changed files. What it found can be put right where that takes only files: you tick what, and see first what will change. Calibre's database is never written.

**Agent**, over [Pi Coding Agent](https://pi.dev)

- Proposes names for videos, names and tags for music, and places in your catalogs. It looks titles up in TVmaze, TMDb, OMDb and MusicBrainz, and on the web when they have no answer.
- Nothing changes until you confirm, and the last renames, tags or moves can be undone.

**The app**

- Tools, checks, tag editing, services of catalogs and the web search are modules, each with a switch in System > Modules.
- A command line: open a file, or print the list of files (`--print-library --json`); `--help` has the rest.

The app was MediaHub before; its settings are taken over at the first start. The whole product is in [docs/spec.md](docs/spec.md), with what is planned marked there; the order of work is in [docs/roadmap.md](docs/roadmap.md).

## Building

Needs Node.js 24 (from 24.15) or 26 and newer, Rust 1.89 or newer and, on Windows on ARM64, LLVM's clang (see `.cargo/config.toml`).

```powershell
npm install
npm run dev          # the app, with its settings in .dev-data
npm run build        # the page and the release executable
npm run clean        # remove build outputs (apps/mediadesk/dist, target)
npm test             # vitest and cargo test
```

## License

[MIT](LICENSE)
