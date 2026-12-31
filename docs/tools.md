# Tools — how operations on files plug in

A tool makes a new file out of a file. The place for tools is `media_core::tools`; the tools themselves and their runs are in the app's `tools`. They are "Edit tracks" and "Convert to a smaller file".

## What a tool is

A tool is one operation on one file. It describes itself and does the work; the window knows the description and has a dialog for the options.

| Part | What it says |
|---|---|
| `id`, `label`, `doing`, `what` | `tool:edit-tracks`, "Edit tracks", "Editing tracks", and a line for the list of modules |
| `takes` | The files it is for, in words, for that list: "Video" |
| `accepts(file)` | Whether it makes sense for this file |
| `needs()` | The programs it runs, as System > Programs finds them |
| `extension(file, options)` | The new file's type, which it keeps when it gets the original's name |
| `run(…)` | Writes the new file, reports progress, can be cancelled |
| `editor(file)`, `has_room(file)`, `is_edit(options)`, `edit(…)` | For a tool that can also change the file itself: the program that does it, whether the file has room for a change, whether the user chose so, and the change |

The tools are listed in `tools::ALL`. The window asks for those of some files and gets `{id, label, keys, problem?}`; they are in the menu of a file and of a folder, under "Tools" in a file's details, and under "Tools" for what is ticked, in the bar over the list and in its menu. For a folder and for what is ticked, a line under the tool says how many files it would take, those in subfolders too; its dialog says so again, and which other files are left out and why. A new tool needs an entry in that list and the dialog for its options, which `media/page.ts` gives in `tools` under the tool's id. `media/tool-dialog.ts` has what such dialogs share: it reads the files, and starts the tool with the choice.

## The rules for every tool

The app keeps these, not each tool, so a tool can't break them:

- **A tool never writes over the original or deletes it.** It makes a new file beside it under a free name, `Name (2).mkv`. The one exception is a change that leaves the content alone, such as a track's name: a tool may make it in the file itself, but only when the window said so and the user agreed. If the program for it is gone by then, nothing is done.
- **Plan, then run.** The window shows what comes of the choice first. The file's size and time must be those the user saw, before the run and after it.
- **The result appears only when it is whole.** A tool writes to a name that ends in `.mediadesk-part`, which Media doesn't list; the app renames it at the end. After a cancel or a failure that file is removed.
- **One job at a time**, the others wait in the order they were asked for.
- Programs are started without a shell, with the paths as separate arguments, and end with the app.

## While it runs

A strip at the bottom of the window shows the file, which one of how many it is, how much of all of them is done by their size, about how long the rest takes once that can be told, and **Stop**; the app can be used meanwhile. Stop ends the file being made and forgets those that wait; the new files that are done stay. A change to a file itself isn't broken off half way, not even when the app closes.

When all are done, the strip says how many new files there are, how much smaller they are, and what wasn't done and why. **Delete the originals…** puts the originals where Delete does, with Windows' own questions, and the new files get their names, so that subtitles beside them and media servers still find them. An original that changed, or whose new file did, is left alone; so is one with several new files, one that is a new file of the same run itself, and one that `ffmpeg` found a hole in, which the strip says.

With several files, each one that is done has its own **Delete the original…** in the list below, also while others are still being made, so that the space is free at once. The same rules hold for it, and an original waits while a tool still needs it or its new file. The common button takes the ones that are left.

With several files, an arrow opens a list of them in the strip, and the app remembers whether it is open. Each file has a row, during the work and after it:

| The file | What its row says |
|---|---|
| Waits | "waiting", and its size |
| Is being worked on | Its own progress, and about how long it still takes |
| Has a new file | How long that took, both sizes, and by how much the new one is smaller |
| Has taken the place of its original | "original deleted", and both sizes |
| Was changed itself | "changed" |
| Wasn't done, or something is wrong with the new file | Why |
| Was stopped, or still waited then | "stopped" |

Closing the app while files are being made asks whether to stop; hiding it in the tray doesn't.

## Edit tracks

For videos in MKV, WebM, MP4, M4V, MOV and AVI. The dialog lists the sound tracks and subtitles, each with a tick: ticked ones stay. A pencil opens a track's name, its language and the marks Default and Forced. For a folder or a selection, files with the same tracks are one group, for which the choice is made once; a group where nothing is different is left alone.

What comes of it depends on the choice:

| Choice | Result |
|---|---|
| Names, languages or marks only, MKV or WebM with room for them, with MKVToolNix | `mkvpropedit` changes the file itself: no new file, no space needed, seconds whatever its size |
| The same without MKVToolNix, without that room, or in another container | A new file, made by `ffmpeg` |
| A track is left out | A new file, made by `ffmpeg`, with the names and marks as chosen |

Not every container keeps everything. AVI has only names of sound tracks, MOV no Forced mark and codes for only some languages, and in MP4 and MOV one track of each kind is always the default one; the dialog offers what the file can have. After the work `ffprobe` reads the file again, and a change that isn't there is said.

MP4 keeps a track's name under `name`, which `ffmpeg` drops unless it is given it as `title`, so it is.

`mkvpropedit` is optional: System > Programs lists it, but the window doesn't complain when it is missing. It is told the tracks by kind and place (`track:a2`), since `ffprobe` may skip a track that it doesn't know.

**Room for the list of tracks.** `mkvpropedit` writes the whole list anew. When it doesn't fit before the picture and sound, `mkvpropedit` puts it at the end of the file, and players that read a file from its start find no tracks and can't play it. `mkvmerge` leaves free space for this, `ffmpeg` doesn't, so files from Convert to a smaller file have none. The app therefore reads the start of the file first (`tools/matroska.rs`): without 512 free bytes the dialog offers a new file, and a change that needs more than there is isn't made. A file whose list is at the end already gets a new file too, in which `ffmpeg` puts the list back at the start.

`ffmpeg` copies what stays as it is (`-c copy`): the picture, the chosen tracks with their marks, chapters, tags, covers and attached fonts. Three things it wouldn't do by itself:

- Left alone, it makes the first track of a kind the default one, so the marks are given to it one by one.
- It reads the cover of an MKV as a picture and would write it as one more video track, so covers are taken out and attached again.
- It is content with a file that breaks off, and with a cover or HDR data that got lost. So the new file is read with `ffprobe` and compared: it must have every track that was to stay, and be as long.

A file with a track that its container can't take from `ffmpeg`, such as some cameras' data in MOV, isn't made, and the strip says so.

For new files `ffmpeg` is used and not `mkvmerge`, because it handles MP4 as well and converting needs it too.

## Convert to a smaller file

It frees space on the disk: `ffmpeg` encodes the picture of a video again, in the same containers that Edit tracks takes, and the original can be deleted at the end. A new file from WebM or AVI is an MKV, since those two don't take what is written.

| Choice | Values |
|---|---|
| Resolution | Same, or 1080p, 720p, 480p where the picture is bigger than that; its shape stays. 4K starts with 1080p, and a file in HEVC, AV1 or VP9 with the next size down, since those hardly get smaller otherwise |
| Format | HEVC, or H.264 for old players |
| Quality | Smaller file, Balanced, Better picture |
| Sound | Only where there is heavy sound (DTS-HD, TrueHD, FLAC, ALAC, PCM): to E-AC-3, 640 kb/s for 5.1, or as it is. More than 5.1 channels become 5.1, and Atmos is lost |
| Made by | The processor (`libx265`, `libx264`), or the graphics chip through Media Foundation (`hevc_mf`, `h264_mf`) |

A compressed track loses from its name what it said of the old format, such as `DTS-HD MA 5.1`; the rest of the name stays.

All else is copied as in Edit tracks: other sound, subtitles, chapters, names, marks, covers and fonts. Interlaced pictures are made whole, and 10 bits stay 10 in HEVC by the processor.

**The size before the work is an estimate.** With the processor the quality is given (`-crf`) and the size comes out as it does. The estimate in `media/converting.ts` goes by the pixels, the frames a second and how many bits the original spends, and was set by trials on films. A file for which it is over 95 % of the original is left alone, and one that comes out no smaller all the same isn't kept.

**The graphics chip gets a bitrate**, because it has no quality to aim at that works everywhere, and by itself takes one far too low. It gets 1.8 times what the processor would need: several times faster, bigger, and still without some of the fine detail in dark pictures. It encodes 8 bits only. With most ways to keep to a bitrate it leaves out frames without a word, so it is told `u_vbr`, and the frames that go in and come out are counted: a file that lacks some isn't kept. What it writes lacks the data that Matroska wants at the start of a track, so for an MKV the picture goes into an MP4 first (`….picture.mediadesk-part`) and is copied from there; for that time it is on the disk twice, which the space in the dialog counts.

**HDR stays as it is**, Dolby Vision too: its colours would have to be kept with their data or brought down to SDR, and neither is built yet. So does a file with several pictures. For a folder or a selection the dialog says which files are left alone and why.

`ffmpeg` runs with a lower priority, so that the computer can be used meanwhile.

## Modules

Each tool is a module of layer 1 in [spec.md](spec.md), beside Edit tags and the services of catalogs; the settings keep those that are off. One that is off in System > Modules is not in the menus, and its commands refuse with `"<Label> is turned off in System > Modules"`. One that is on but lacks its program stays in the menu, dimmed, with the reason.

**Built in, not loaded.** A tool is compiled into the app. Plugins loaded from files would need a stable interface and trust in foreign code that runs with the user's rights, for tools nobody has written yet. Custom actions already cover "run my own program on this file": they stay as they are and are listed in the same menu after the tools.

If tools from outside are needed later, the way is a description file that names a program, its arguments and its options, read by one more built-in tool. Nothing above has to change for it.

## What comes next

Converting HDR. What is wrong with a file is for a check to say, not for a tool: see [checks.md](checks.md).
