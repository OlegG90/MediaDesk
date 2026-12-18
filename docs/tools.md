# Tools — how operations on files plug in

A design, not built yet. Олег's request, 2026-12-18: the details of a video should show its tracks and how they are encoded; from them he sometimes decides to drop sound tracks or subtitles, or to convert to a lower resolution. Those two operations are out of scope for now. What is in scope is the place they will plug into, as modules.

## What a tool is

A tool is one operation on one file: "Remove tracks", "Convert to a lower resolution". It is a module in `media-core` or in a section's crate that describes itself and does the work; the window knows only the description.

| Part | What it says |
|---|---|
| `id`, `label` | `tool:remove-tracks`, "Remove tracks…" |
| `accepts(file)` | Whether it makes sense for this file: "Remove tracks" needs more than one track besides the picture |
| `ready()` | Whether what it needs is there: `mkvmerge`, `ffmpeg`. If not, why |
| `plan(file, options)` | What it would do, without writing: the new file's name, its estimated size, what is lost |
| `run(plan, job)` | Does it, reports progress, can be cancelled |

A list of tools is made at the start of the app. The window asks for the tools of a file and gets `{id, label, problem?}`; a new tool needs no change to the file menu or the details pane.

## The rules for every tool

The app keeps these, not each tool, so a tool can't break them:

- **The original is never written over or deleted.** A tool writes a new file beside it under a free name. Replacing the original is the user's own step, through Delete and Rename.
- **Plan, then run.** The window shows the plan and sends back its id and the choices. The file's size and time are checked again before the run, as in rename.
- **The result appears only when it is whole.** A tool writes to a temporary name; the app renames it at the end. After a cancel or a failure the temporary file is removed.
- **One job at a time**, the others wait. Closing the app while a job runs asks first (`media_core::busy`).
- Programs are started without a shell, with the paths as separate arguments.

## Modules

Each tool is a module of layer 1 in [spec.md](spec.md). One that is off in System > Modules is not in the menus, and its commands refuse with `"<Label> is turned off in System > Modules"`. One that is on but lacks its program stays in the menu, dimmed, with the reason.

**Built in, not loaded.** A tool is compiled into the app. Plugins loaded from files would need a stable interface and trust in foreign code that runs with the user's rights, for tools nobody has written yet. Custom actions already cover "run my own program on this file": they stay as they are and are listed in the same menu after the tools.

If tools from outside are needed later, the way is a description file that names a program, its arguments and its options, read by one more built-in tool. Nothing above has to change for it.

## What to build now

1. Details: more from `ffprobe` (profile, level, frame rate, bit depth, HDR, each track's bitrate, channels, title, default and forced marks) and the new pane.
2. The interface above and the list of tools, empty, with tests on a made-up tool. The "Tools" button and the Modules page show only when there is something to list.

Later, each on its own: "Remove tracks" (`mkvmerge`, no re-encoding), then "Convert to a lower resolution" (`ffmpeg`).

## Open

- Whether "Remove tracks" needs to work on several files at once, such as a season with the same tracks.
