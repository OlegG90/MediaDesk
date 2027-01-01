# Checks — what is wrong with a file, and what to do about it

This is about single files. The check of a whole Calibre library is in [calibre.md](calibre.md); it can also do something about missing pictures, as Calibre keeps the cover beside the book.

A check reads a file and says what is wrong with it. It never changes the file. For each thing it found it also says what can be done, and the user decides. The first one is **Check books**, for EPUB and FB2.

## What a check is

A tool ends with a new file, or with a change to one; a check ends with **findings**. So checks are a kind of module of their own, beside the tools of [tools.md](tools.md).

| Part | What it says |
|---|---|
| `id`, `label`, `what` | `check:books`, "Check books", and a line for the list of modules |
| `takes` | The files it is for, in words, for that list: "EPUB", "FB2" |
| `accepts(file)` | Whether it makes sense for this file |
| `check(file)` | Reads the file and returns the findings |
| `repair(file)` | Writes a new file without the findings that can be repaired |

The trait is `Check` in `media_core::checks`. A repair runs as a tool does, so the strip, the free name and the deleting of originals are those of the tools.

A **finding** has a text, the place in the file it is about, its weight, and what can be done.

| Weight | Meaning |
|---|---|
| Error | A reader may not open the book, or a part of its text is missing |
| Warning | The book opens, but something isn't as the format wants it |

| What can be done | When | How |
|---|---|---|
| **Repair** | The app knows the right answer, and nothing of the content is lost | A new file beside the original, by the rules of tools: free name, whole or not at all, and at the end the offer to delete the original |
| **Edit tags** | A title, an author or the language is missing | Opens the book's tags right there, as in the details, and saves them to the file |
| Nothing | What is missing isn't in the file: a chapter, a picture, broken bytes | The finding says so. Another copy of the book is the only help |

## In the window

**Check…** is in the menu of a file, of a folder, and of what is ticked, under Tools there; for a folder it takes the books in it and in the folders within it. A dialog opens and the check begins at once, since it changes nothing. It can be stopped.

- At the top is how many books are fine, how many have errors and how many only warnings. Those that are protected or couldn't be read are counted apart.
- Under it are the books with findings, the worst first. Each unfolds into its findings, and each finding has its button or says that nothing can be done. Books without findings are only counted.
- **Edit tags** unfolds the title, authors and language under the finding, so the list stays in sight. After saving, the book is checked again. The dialog doesn't close over what was typed and not saved, and when another page hides it, it comes back with that before it checks anything else.
- **Repair** at the bottom does it for all the ticked books at once; the number on the button says how many. The strip at the bottom of the window shows the progress, as for tools.
- A new file is checked again before it gets its name. If a finding that was to be repaired is still there, or there is a new one, the new file isn't kept. When errors are left that can't be repaired, the strip says so, and that original isn't among those it offers to delete.
- A file that changed since it was checked isn't repaired; the strip says that it was left alone.

The findings aren't kept: a check is quick, and the file may change.

## Check books

For `.epub`, `.fb2` and `.fb2.zip`. It looks at the structure and doesn't replace EPUBCheck: how the book looks isn't checked.

| EPUB | Weight | What can be done |
|---|---|---|
| Isn't a zip that can be read, or an entry fails its CRC | Error | Nothing |
| `mimetype` is missing, isn't first, is compressed, or says something else | Error | Repair |
| No `container.xml`, or no package where it points | Error | Repair, when there is exactly one `.opf` in the file |
| The package isn't well-formed XML, or has no manifest or spine | Error | Nothing |
| A file of the manifest is missing | Error | Nothing |
| A picture of the manifest is missing | Warning | Repair, when no page and no style names it and it isn't the cover: the line is taken out. Otherwise nothing |
| The spine names what isn't in the manifest | Error | Nothing |
| A chapter isn't well-formed XML | Error | Nothing |
| No title | Error | Edit tags |
| No identifier | Error | Repair: a new one is made |
| No author, or no language | Warning | Edit tags |

The names for characters that XHTML has, such as `&nbsp;`, are well-formed. Fonts that are only obfuscated are as they should be. A book with DRM is said to be protected and isn't checked further or repaired.

| FB2 | Weight | What can be done |
|---|---|---|
| Isn't well-formed XML | Error | Nothing |
| The root isn't `FictionBook`, or there is no body | Error | Nothing |
| No title, or an empty one | Error | Edit tags |
| No author with a name, or no language | Warning | Edit tags |
| One of several authors has no name | Warning | Nothing |
| A body has no section; for the notes too | Warning | Nothing |
| A picture that the text or the cover names is missing, or its data is broken | Warning | Nothing |
| A link leads nowhere, such as to a note that isn't there | Warning | Nothing |

The file's own encoding is followed, `windows-1251` too.

It is written in Rust and needs no other program.

## What comes next

Checks of other kinds of files, such as whether a video can be read to its end, are modules of the same kind. None is planned yet.
