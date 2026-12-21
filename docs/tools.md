# Tools — how operations on files plug in

A tool makes a new file out of a file. The place for tools is `media_core::tools`; the tools themselves and their runs are in the app's `tools`. The only one so far is "Edit tracks".

## What a tool is

A tool is one operation on one file. It describes itself and does the work; the window knows the description and has a dialog for the options.

| Part | What it says |
|---|---|
| `id`, `label`, `doing`, `what` | `tool:edit-tracks`, "Edit tracks", "Editing tracks", and a line for the list of modules |
| `accepts(file)` | Whether it makes sense for this file |
| `needs()` | The programs it runs, as System > Programs finds them |
| `extension(file, options)` | The new file's type |
| `run(…)` | Writes the new file, reports progress, can be cancelled |
| `editor(file)`, `is_edit(options)`, `edit(…)` | For a tool that can also change the file itself: the program that does it, whether the user chose so, and the change |

The tools are listed in `tools::ALL`. The window asks for those of some files and gets `{id, label, keys, problem?}`; they are in the menu of a file and of a folder, and under "Tools" in a file's details. A new tool needs an entry in that list and the dialog for its options, which `media/page.ts` gives in `tools` under the tool's id.

## The rules for every tool

The app keeps these, not each tool, so a tool can't break them:

- **A tool never writes over the original or deletes it.** It makes a new file beside it under a free name, `Name (2).mkv`. The one exception is a change that leaves the content alone, such as a track's name: a tool may make it in the file itself, but only when the window said so and the user agreed. If the program for it is gone by then, nothing is done.
- **Plan, then run.** The window shows what comes of the choice first. The file's size and time must be those the user saw, before the run and after it.
- **The result appears only when it is whole.** A tool writes to a name that ends in `.mediadesk-part`, which Media doesn't list; the app renames it at the end. After a cancel or a failure that file is removed.
- **One job at a time**, the others wait in the order they were asked for.
- Programs are started without a shell, with the paths as separate arguments, and end with the app.

## While it runs

A strip at the bottom of the window shows the file, which one of how many it is, the progress, and **Stop**; the app can be used meanwhile. Stop ends the file being made and forgets those that wait; the new files that are done stay. A change to a file itself isn't broken off half way, not even when the app closes.

When all are done, the strip says how many new files there are, how much smaller they are, and what wasn't done and why. **Delete the originals…** puts the originals where Delete does, with Windows' own questions, and the new files get their names, so that subtitles beside them and media servers still find them. An original that changed, or whose new file did, is left alone; so is one with several new files, one that is a new file of the same run itself, and one that `ffmpeg` found a hole in, which the strip says.

Closing the app while files are being made asks whether to stop; hiding it in the tray doesn't.

## Edit tracks

For videos in MKV, WebM, MP4, M4V, MOV and AVI. The dialog lists the sound tracks and subtitles, each with a tick: ticked ones stay. A pencil opens a track's name, its language and the marks Default and Forced. For a folder, files with the same tracks are one group, for which the choice is made once; a group where nothing is different is left alone.

What comes of it depends on the choice:

| Choice | Result |
|---|---|
| Names, languages or marks only, MKV or WebM, with MKVToolNix | `mkvpropedit` changes the file itself: no new file, no space needed, seconds whatever its size |
| The same without MKVToolNix, or in another container | A new file, made by `ffmpeg` |
| A track is left out | A new file, made by `ffmpeg`, with the names and marks as chosen |

Not every container keeps everything. AVI has only names of sound tracks, MOV no Forced mark and codes for only some languages, and in MP4 and MOV one track of each kind is always the default one; the dialog offers what the file can have. After the work `ffprobe` reads the file again, and a change that isn't there is said.

MP4 keeps a track's name under `name`, which `ffmpeg` drops unless it is given it as `title`, so it is.

`mkvpropedit` is optional: System > Programs lists it, but the window doesn't complain when it is missing. It is told the tracks by kind and place (`track:a2`), since `ffprobe` may skip a track that it doesn't know.

`ffmpeg` copies what stays as it is (`-c copy`): the picture, the chosen tracks with their marks, chapters, tags, covers and attached fonts. Three things it wouldn't do by itself:

- Left alone, it makes the first track of a kind the default one, so the marks are given to it one by one.
- It reads the cover of an MKV as a picture and would write it as one more video track, so covers are taken out and attached again.
- It is content with a file that breaks off, and with a cover or HDR data that got lost. So the new file is read with `ffprobe` and compared: it must have every track that was to stay, and be as long.

A file with a track that its container can't take from `ffmpeg`, such as some cameras' data in MOV, isn't made, and the strip says so.

For new files `ffmpeg` is used and not `mkvmerge`, because it handles MP4 as well and converting will need it too.

## Modules

Each tool is a module of layer 1 in [spec.md](spec.md), beside Edit tags and the services of catalogs; the settings keep those that are off. One that is off in System > Modules is not in the menus, and its commands refuse with `"<Label> is turned off in System > Modules"`. One that is on but lacks its program stays in the menu, dimmed, with the reason.

**Built in, not loaded.** A tool is compiled into the app. Plugins loaded from files would need a stable interface and trust in foreign code that runs with the user's rights, for tools nobody has written yet. Custom actions already cover "run my own program on this file": they stay as they are and are listed in the same menu after the tools.

If tools from outside are needed later, the way is a description file that names a program, its arguments and its options, read by one more built-in tool. Nothing above has to change for it.

## What comes next

"Convert to a lower resolution", also with `ffmpeg`.
