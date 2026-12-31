# Media Desk

An app for work on the media files on your computer: video, audio, subtitles and books, in local and network folders. A personal tool for Windows 11, built with Tauri 2.

`mediadesk.exe` is portable: no installer, and the settings live next to it when its folder is writable.

## Download

`mediadesk-x64.exe`, or `mediadesk-arm64.exe` for Windows on ARM, from [Releases](https://github.com/OlegG90/MediaDesk/releases). The files aren't signed, so Windows may warn at the first start. `ffmpeg` with `ffprobe`, MKVToolNix and Pi are installed apart; the app says what is off without them.

## Features

- Folders, local or on the network, that keep their files listed while offline.
- Subfolders and files as rows or icons with the extension and codec; search, filters by kind, format and codec, sorting.
- Details in the right panel: the picture, sound tracks and subtitles of a video (from `ffprobe`), the tags, sound and lyrics of a sound file, the tags of an EPUB or FB2.
- Tag editing, and renaming by templates for films, episodes and audio, with a preview.
- Removing sound tracks and subtitles from a video or a whole season, or changing their names, languages and marks, without re-encoding (with `ffmpeg`, and `mkvpropedit` of MKVToolNix if it is there).
- Converting videos to smaller files, one or a whole season, with the processor or the graphics chip (with `ffmpeg`).
- Checking EPUB and FB2 files, one or a whole folder: what is wrong, and what can be done about it, such as a repaired copy. Their tags can be edited.
- Open with any app registered for the file, custom actions.
- Copy or move to another folder and delete, one file or several, done by Windows as in Explorer; make folders.
- An agent over [Pi Coding Agent](https://pi.dev) that proposes names for videos, names and tags for music, and places in your catalogs; nothing changes until you confirm.
- A command line: open a file, or print the list of files (`--print-library --json`).

The app was MediaHub before; its settings are taken over at the first start. What is planned is in [docs/roadmap.md](docs/roadmap.md), the whole product in [docs/spec.md](docs/spec.md).

## Building

Needs Node.js, Rust and, on Windows on ARM64, LLVM's clang (see `.cargo/config.toml`).

```powershell
npm install
npm run dev
npm run build        # the page and the release executable
npm run clean        # remove build outputs (apps/mediadesk/dist, target)
npm test             # vitest and cargo test
```

## License

[MIT](LICENSE)
