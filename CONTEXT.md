# Media Desk — the words

One word has one meaning in the code, the docs and the window. A new term is added here in the change that brings it. What the things do is in [docs/spec.md](docs/spec.md); why they are so is in [docs/decisions.md](docs/decisions.md).

## Files and where they are

| Term | Meaning | In the code | Not to be called |
|---|---|---|---|
| **Media** | The page with the added folders and their files | `ui/media` | Video, Music: sections of MediaHub |
| **Source** | A folder added to Media, on this computer or on the network. The window calls it an added folder | `library::Source` | catalog, library |
| **Virtual library** | All the sources with the files found in them, kept in the index cache. What `--print-library` prints | `library::Library` | library alone |
| **Entry** | A file as the last scan found it. Its **key** is its source and the path in it | `library::Entry` | |
| **Kind** | Of a file: video, audio, subtitles, book or other. Of a library: films, series, music or mixed | `media::FileKind`, `catalogs::Kind` | type |

## Catalogs

| Term | Meaning | In the code | Not to be called |
|---|---|---|---|
| **Service** | What keeps media in libraries: Jellyfin and Navidrome on a server, Calibre in a folder. Each is a module | `catalogs::service` | server: that is the computer it runs on |
| **Catalog** | A service that is connected: with its address and its libraries, or, for Calibre, the folder of one library. A folder that only holds files is a source | `catalogs::Catalog` | source, database |
| **Library** | One of a catalog's libraries, such as Films. It has folders | `catalogs::Library` | catalog |
| **Main library** | The library for what is new of a kind, when several would do | `settings::Settings` | default library |
| **Shelf** | One folder of a library that this computer can reach; only in the code | `catalogs::shelves` | |
| **Snapshot** | The books and files of a Calibre library as a check found them, kept to compare later checks with | `calibre::Snapshot` | backup: it has no books in it |
| **Place** | The library and the folder in it where a file belongs | `media_core::placing` | |

## Work on files

| Term | Meaning | In the code | Not to be called |
|---|---|---|---|
| **Module** | A part of the app that can be turned off in System > Modules | `modules::Module` | plugin: nothing is loaded from files |
| **Tool** | A module that does one operation on a file, such as Edit tracks. What Pi may call is always **the agent's tool** | `tools::Tool`; `agent/mediadesk.js` | action |
| **Action** | A command of the user's own that is run on a file: "custom action" | `actions::Action` | tool |
| **Check** | A module that says what is wrong with a file and never changes it, such as Check books | `checks::Check` | tool, validation |
| **Library check** | The comparing of a Calibre library with its database and a snapshot. It looks at the whole library, a check at one file | `calibre` | check alone |
| **Fix** | What is done in a Calibre library about the findings that the user ticked: repair, delete, put a cover in, write the title and authors. One that a single book's check makes is a repair | `calibre` | repair for all of them |
| **Finding** | One thing that a check found, with its weight, error or warning, and what can be done about it, its remedy | `checks::Finding` | issue |
| **Repair** | Making a new file without the findings that the app can put right | `checks::Repair` | fix |
| **Program** | A program that isn't a part of the app and that it runs: ffprobe, ffmpeg, mkvpropedit, Pi | `programs::Program` | tool |
| **Template** | A pattern of names, such as `{n}.({y})` | `settings::NameTemplates`, `settings::FolderTemplates` | |

## The agent

| Term | Meaning | In the code | Not to be called |
|---|---|---|---|
| **Agent** | The chat panel over Pi Coding Agent. It proposes and never writes files | `agent` | |
| **Pi** | Pi Coding Agent, the program that the agent runs on | `agent::pi` | |
| **Database** | Where the agent looks up titles and albums: TVmaze, TMDb, OMDb, MusicBrainz | `lookups::Database` | source, catalog |
| **Plan** | The changes that were proposed, checked by the app, before the user agrees | `rename::Plan` | |
| **Preview** | The plan as the user sees it, with a tick for each change | `rename::Preview` | |

## Names of the app

The app is **Media Desk** and its executable `mediadesk.exe`. **MediaHub**, **VDesk** and **MDesk** are the programs it replaced on 2026-12-19; the names stay only where their settings are taken over.
