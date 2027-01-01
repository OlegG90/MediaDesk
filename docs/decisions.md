# Media Desk — Decisions

The decisions in force, with the reasons. How the app behaves is in [spec.md](spec.md), [tools.md](tools.md) and [agent.md](agent.md); this says why. The words are explained in [CONTEXT.md](../CONTEXT.md).

A new decision is added in the change that carries it out. One that no longer holds is replaced: the new entry says what it was before.

## The app

| Date | Decision | Why |
|---|---|---|
| 2026-12-19 | **One app of its own for work on media files.** Before, MediaHub was an umbrella over a book, a video and a music app; `zero_version_app` marks that code | It is for changing files, not a common door to three apps. Book Reader is for reading; work on the files of books is done here |
| 2026-12-19 | **One page, Media**, for video and audio; all settings are in System | The base is what the Video section did already |
| 2026-12-16 | **Tauri 2 with a page in the style of WinUI 3**, not native WinUI 3 | The same stack and process as the maintainer's other apps |
| 2026-12-16 | **A core that is never modular, and modules that can be turned off** | A small surface that behaves predictably |
| 2026-12-21 | **What is new is a module**, and a part of the core only when it applies to the whole app | The rest works without it. The rule is in [AGENTS.md](../AGENTS.md) |
| 2026-12-18 | **Programs that aren't a part of the app are looked for at the start**, and the app says what is off without them | One that is missing mustn't break the rest |
| 2026-12-18 | **A public repository under MIT**, with branches and pull requests that the maintainer merges | It replaced a local repository with work right in `main` |

## Files

| Date | Decision | Why |
|---|---|---|
| 2026-12-17 | **A file is known by its source and path**, not by its content | Simpler, and enough: the app does the renaming itself |
| 2026-12-17 | **No posters or thumbnails for videos** | Not needed |
| 2026-12-17 | **Open with works as in Windows**: the registered apps, the last one used first | It is familiar, and video and audio get apps of their own without a setting |
| 2026-12-18 | **Copying, moving and deleting are done by Windows** | Its progress, its questions and the Recycle Bin are there already |
| 2026-12-17 | **FileBot isn't needed for renaming**; it can be a custom action | The app shouldn't depend on another program for that |
| 2026-12-19 | **Tags can be edited by hand**, and the usual name of a sound file is `{artist} - {title}` | |

## Catalogs

| Date | Decision | Why |
|---|---|---|
| 2026-12-19 | **A catalog is a connected service**, from which the app learns the libraries and their folders. Before, it was to be a client for browsing and playing | Jellyfin and Navidrome have clients; what was missing is getting files into them |
| 2026-12-21 | **Each service is a module** | Another one, such as Plex, is a new module; the rest of the app doesn't know which service it is |
| 2026-12-20 | **Catalogs are a panel of System**, not an item of the navigation | They are set up once, and then the agent uses them |
| 2026-12-19 | **Files are moved into a catalog**; a copy stays if the user wants it | |
| 2026-12-19 | **The library is chosen by its name, the country and the genre, and the country comes before the genre.** The main library takes the rest | A service may have several libraries of films, so one main library isn't enough |
| 2026-12-19 | **A library of mixed kinds gets files only when it is the main one or the user asks** | What belongs there can't be told from the files |
| 2027-01-01 | **A Calibre library is a catalog too, added by its folder.** Before, a catalog was never a folder | Calibre keeps books in a library with a database, as the services do with media; it only has no server |
| 2027-01-01 | **Calibre libraries are only read**: no repairs, and no books put into them | What is wrong comes from syncing and backups, and is put right there or in Calibre. A file put in beside Calibre would be one that it doesn't know |
| 2027-01-01 | **What a check of a Calibre library found can be put right in the app, in files only.** Before, the library was only read. `metadata.db` is still never written | Hundreds of findings can't be dealt with one by one in Explorer. The records are Calibre's own, and it may be running |
| 2027-01-01 | **A picture that a book hasn't got is a warning**, not an error | The text is whole, and the book can be read |
| 2027-01-01 | **A snapshot is saved by the user, outside the library** | Saved by itself, a broken library would become the measure; inside, the syncing would reach it |
| 2026-12-17 | **Keys and passwords are in Windows Credential Manager** | They don't lie readable in the settings file |

## The agent

| Date | Decision | Why |
|---|---|---|
| 2026-12-16 | **The agent runs on the installed Pi Coding Agent** | No loop with a model to write and keep up |
| 2026-12-17 | **The model and its provider are set up in Pi**; no local model is planned. Names and paths may go to the provider, once the user agrees | Media Desk doesn't manage models, it only calls Pi |
| 2026-12-18 | **Pi has only the agent's tools**, which Media Desk gives it: no files and no shell | The app keeps control: it checks the plan and writes the files itself |
| 2026-12-20 | **For music the agent proposes tags and names**, and leaves covers and lyrics alone | |
| 2026-12-22 | **The agent may search the web when the databases have no answer.** Before, it had only the databases | Some titles are in none of them |

The other decisions about the agent, with the trials behind them, are in [agent.md](agent.md).

## Tools

| Date | Decision | Why |
|---|---|---|
| 2026-12-20 | **Tracks are taken out with `ffmpeg`**, not `mkvmerge`, into a new file beside the original | It handles MP4 too, and converting needs it anyway |
| 2026-12-20 | **Names, languages and marks alone are changed in the MKV itself**, with `mkvpropedit`, which is optional | Seconds instead of a copy of the whole file |
| 2026-12-25 | **Only where the MKV has room for them.** Without it a new file is made, also with `mkvpropedit` there | `mkvpropedit` puts a list of tracks that got too long at the end of the file, and some players can't play it then |
| 2026-12-31 | **EPUB and FB2 are checked by the app itself**, in Rust, and their tags are edited in it. The way tried before, Python scripts run as custom actions, was dropped | After a check one must be told what to do about what was found, and the app never sees what comes of an action. Scripts would also need Python beside a portable app |
| 2026-12-31 | **Checks are a kind of module of their own**, not tools | A tool makes a file, a check only says what it found |
| 2026-12-31 | **The original of a file that is done can be deleted while others are still being made**, one by one; before, only all of them at the end | Converting is there to free space, and a long queue may need it before it ends |
| 2026-12-31 | **What is ticked has the tools of a folder**, under one button Tools, with the checks in it too. The custom actions stay with one file | The bar has room for one button, not for one of each tool. What an action does with many files the app can't know |
| 2026-12-31 | **System > Modules is the registry of what the app can do with files**; there is no page of its own for tools and checks. It says for which files each one is | Each module describes itself there already and has its switch. A second list would say the same |
| 2026-12-31 | **A custom action says for which kinds of files it is.** One without any stays in the menu of every file | An action for subtitles is only in the way in the menu of a film. The actions made before go on as they were |

Why tools are built in and not loaded as plugins is in [tools.md](tools.md).
