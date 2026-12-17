# MediaHub

One window for the media files on your computer: video, music and books, from local and network folders. A personal tool for Windows 11, built with Tauri 2.

- **MediaHub** (`mediahub.exe`) puts the sections in one window, with one tray icon.
- **VDesk** (`vdesk.exe`) is the Video section as an app of its own: the files of the folders you add, their codecs and details from `ffprobe`, playback in the apps Windows has for them, custom actions.
- **MDesk** (`mdesk.exe`) is the same for Music.
- **Books** shows [Book Reader](https://github.com/OlegG90/book-reader)'s library in MediaHub's window.

Each executable is portable: no installer, and the settings live next to it when its folder is writable. Only one app at a time holds a section's library; another asks to take it over.

## Features

- Folders, local or on the network, that keep their files listed while offline.
- Subfolders and files as rows or icons with the extension and codec; search, filters by format and codec, sorting.
- Open with any app registered for the file, details beside the list.
- Copy to another folder and delete, done by Windows as in Explorer.
- A command line for VDesk and MDesk: open a file, or print the library (`--print-library --json`).

What is planned (renaming by template, the agent, online catalogs) is in [docs/roadmap.md](docs/roadmap.md). The whole product is described in [docs/spec.md](docs/spec.md).

## Building

Needs Node.js, Rust and, on Windows on ARM64, LLVM's clang (see `.cargo/config.toml`).

```powershell
npm install
npm run dev          # MediaHub; dev:video and dev:music for the apps
npm run build        # the pages and the three release executables
npm test             # vitest and cargo test
```

## License

[MIT](LICENSE)
