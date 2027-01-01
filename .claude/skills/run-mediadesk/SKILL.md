---
name: run-mediadesk
description: Build and start a test copy of Media Desk on Windows with made-up videos, sound files, subtitles and books, away from the maintainer's settings, folders and running app. Use whenever the app has to be started to check a change, take a screenshot or reproduce a bug.
---

# Run a test copy of Media Desk

It needs Windows with a desktop, and `ffmpeg` on `PATH`. In a cloud session there is neither the window nor the
maintainer's computer: say in the pull request that the running app wasn't checked.

1. **Build and start**, from the repository root, in the background (the first build takes minutes):

   ```
   node .claude/skills/run-mediadesk/start.mjs <data folder>
   ```

   The folder is a new one in the scratchpad; the script refuses one with files it didn't make. It builds this
   checkout, puts a copy of the exe there with settings of its own, makes the files in `media`, and starts the
   app with the services that need a key and the web search turned off. A later start in the same folder keeps
   the settings and the files; delete `media` to have them made again.

   Calibre stays on, since it is only a folder: in System > Catalogs add `Calibre library` from the data folder,
   which has something wrong of each kind, and no other library.

   To check Edit tracks with MKVToolNix that isn't on `PATH`, add `--program mkvpropedit=<path to mkvpropedit.exe>`.

2. **Check** the window with computer use; grant it by the path of the exe in the data folder, since the
   maintainer's copy is called Media Desk too. The list and the details can be used in the background; the menus
   (Tools, a right click) need control of the whole screen, so tell the maintainer before asking for it. Look at what the change does first, then at what is near it.
   Then check the files themselves, for example with `ffprobe`: a file that a tool made has to play.

3. **Stop** it by the process number the script printed: `node -e "process.kill(<number>)"`. Closing the window
   may leave the app in the tray. Never stop `mediadesk` by its name, and don't use `--quit` of another exe: that
   is the maintainer's app.

## What the copy shares with the real app

The keys in Windows Credential Manager are common to every copy, and so is starting with Windows. In the copy never:

- add, change or remove a key in System, or turn on a service that needs one or the web search in System > Modules;
- switch "Launch at startup" in System > General;
- add a folder or a Calibre library of the maintainer's, or a network folder;
- send anything to the agent, which uses the maintainer's account at the model's provider, unless they asked for it.

What needs a service, the network or the agent is the maintainer's to check; say so in the pull request.
Nor does a build of an unmerged branch go into the folder of the maintainer's daily copy: there it takes
their real settings.
