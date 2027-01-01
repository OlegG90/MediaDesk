# Calibre — a library of books, and what is wrong with it

A Calibre library is a folder with the books in it and a database, `metadata.db`, that says which books there are. Folders that are synced or restored from a backup come apart from that database, and Calibre doesn't show it: a file that the database doesn't know is never seen. Media Desk takes such a library as a [catalog](spec.md#catalogs) and compares the two.

**The check only reads.** What it found can then be [put right](#fixes), as far as that takes only files: the user chooses what, and sees first what will change. Media Desk never writes `metadata.db`; what has to change in the records is changed in Calibre.

It is a module of the kind *services of catalogs*, `catalog:calibre`, with one switch for the catalog, its check and the fixes: none is of use without the others. While it is off, no Calibre library can be added or checked; those added stay on the list.

## The catalog

- **Add catalog** offers Calibre beside Jellyfin and Navidrome. It asks for a folder, on this computer or on the network, and nothing else: there is no address and no key. A folder without a `metadata.db` that can be read as Calibre's is refused, and so is one that is added already.
- Each Calibre library has a folder and a database of its own, so each is a catalog of its own. The card shows the folder, how many books there are, and the last snapshot.
- A library that can't be reached keeps what was read last, as with the services.
- It is no place for files yet: it isn't among the main libraries, "Put into a catalog…" doesn't offer it, and the agent doesn't see it. A book put into the folder without Calibre would be one of the files that it doesn't know. Adding books through Calibre itself is a task of its own.
- **Remove** takes it off the list and leaves the library alone. Its snapshots stay, and are there again when the library is added again.

## The check

**Check library** on the card opens a page under Catalogs and begins at once. It can be stopped; what was found by then is shown, and the page says that it isn't all. It goes on while another page is open; the card says how far it is, and keeps the result until the next check or until the app is closed. One library is checked at a time.

1. **The records.** `metadata.db` is copied to a temporary folder, with its journal if there is one, and the copy is opened: SQLite may write to a database that it opens, even only to read it. A journal can name another file by any path, which SQLite would look for; the copy of the journal has no such name. SQLite's own check says whether it is whole. If it isn't, the page says so first, and goes on with what can be read.
2. **The files.** What the folder holds is compared with the paths in the records (`books.path`, `data.name` and the format). The number in a folder's name proves nothing: another book may have it.
3. **The books.** Every file is read to its end, for its hash (SHA-256) and, if it is an EPUB or an FB2, for what is wrong with it and its title and authors.
4. **The snapshot**, when there is one.

Calibre or a syncing program may change the library meanwhile. Before something is said to be missing or unknown, it is looked for again, in the folder and in the records. If `metadata.db` has changed by the end, the page says so and offers to check again.

Calibre's own files aren't findings: `metadata.db`, `metadata_db_prefs_backup.json`, `metadata_pre_restore.db`, `full-text-search.db`, the folders `.caltrash` and `.calnotes`, and in a book's folder `cover.jpg`, `metadata.opf` and the folder `data`. Nor are what Windows leaves in folders (`Thumbs.db`, `desktop.ini`), and the folders that a NAS or a syncing program keeps for itself, such as `@eaDir`, `#recycle` and all that begin with a dot.

### What it finds

| Group | Weight | What is in it |
|---|---|---|
| **Books without their file** | Error | A record whose file, or whole folder, isn't there. It says which formats are left |
| **Damaged books** | Error | A file that is empty or can't be read, a folder that can't be listed, and the errors of [Check books](checks.md#check-books) in EPUB and FB2. Its warnings are left out, but for pictures: they aren't marks of a failed copy |
| **Pictures that the book hasn't got** | Warning | An EPUB or FB2 that names a picture which isn't in the file. Pictures are looked for in the file itself: `cover.jpg` beside it is Calibre's own, made when the book was added, and may be there when the book's is not. The text is whole |
| **Files that Calibre doesn't know** | Warning | A book's file that no record names, also one in the folder of a book that Calibre has. Each is one of three: **the same file** as a book in the records, **the same text** as one, or **the only copy here**. Two such files that are the same say so of each other, and a damaged EPUB or FB2 is said to be damaged |
| **Folders without a book** | Warning | No record names the folder, and no book is in it; at most a cover and `metadata.opf` |
| **Traces of syncing** | Warning | Conflict copies (`*.sync-conflict-*` of Syncthing), files that didn't finish (`.syncthing.*.tmp`, `*.part`, `*.crdownload`), and empty files that no record names. A conflict copy is compared with the file whose name it has: it is **the same**, **has other contents**, or that file isn't there. One of `metadata.db` is read, from a copy as the database is, and the finding says how many books it has that the library hasn't. The names that MEGA uses are added once they were seen on real files |
| **The same file in several books** | Warning | Byte for byte the same under more than one record |
| **Another title or author in the file** | Warning | EPUB and FB2 whose own title or authors aren't those of the record. Case, spaces, punctuation and the order of a name's parts don't count. Where only the authors differ, and each differs only by parts that one side has more of (`Jan M. Sample` and `Jan Sample`), it is told apart from the rest |

- A file that no record names is in one group only: traces of syncing if it is one, otherwise files that Calibre doesn't know. An empty file that a record names is a damaged book.
- **A book's file** is one of a format that Calibre takes for a book. Other files that no record names are left out.
- Of folders without a book that are in each other, only the outer one is listed.
- **The same text** is looked for in EPUB and FB2, by the words without the markup, when there are at least a hundred letters. MOBI, AZW3, PDF and the rest are compared only as files: to read their text takes another program.
- With *Check books* or *Edit book tags* turned off in System > Modules the groups stay: those switches are for what is done with single files.

### The page

- At the top are how many books and files were checked, whether the database is whole, and how many errors and warnings there are. Changes since the snapshot are counted apart.
- Under it are the groups, errors first, each with its number. A group unfolds into its files, each with its place in the library and what is to be said of it. An empty group isn't shown. Long groups are shown in parts.
- **Show** opens Explorer at the file, or at the nearest folder that is there.
- In a group the findings are parted by what can be done. Each part has a line that says what these are and what helps, and, where there is a fix, a button for it and a tick for each finding. See [Fixes](#fixes).
- **Ignore** leaves a finding out of this check and the next ones, such as a picture that no copy of the book has. The line at the top says how many are ignored, and opens them to take that back. They are kept with the library's id beside the snapshots, each by its group, its path and what is said of it: when that changes, it is told again.
- **Save list…** writes all the findings to a CSV file where the user chooses, but not in the library.

## Fixes

| Group | Fix | Ticked at first |
|---|---|---|
| Books without their file | None here: put the file back from a backup, or remove the book in Calibre | |
| Damaged books, when [Check books](checks.md#check-books) can repair all that is wrong, such as no identifier | **Repair**, as there | Yes |
| Damaged books, when the file has no title | **Write Calibre's into the files**, as for another title or author | Yes |
| Damaged books, the rest | None: only another copy of the book helps | |
| Pictures: the cover, when `cover.jpg` is in the book's folder | **Put the cover in**: `cover.jpg` goes into the file under the name that the book has for it | Yes |
| Pictures: an EPUB lists one that no page and no style names, and that isn't its cover | **Repair**: the line is taken out of the list. No reader shows anything there | Yes |
| Pictures: the others | **Take out the gaps**: what names the picture is taken out of the text, so that no reader shows an empty frame. The picture itself can't be brought back | No |
| Traces of syncing: a conflict copy that is the same, a file that didn't finish when the whole one is there, an empty file | **Delete** | Yes |
| Traces of syncing: the others | **Delete**. The finding gives the size and the date of both files | No |
| Files that Calibre doesn't know: the same file as a book's | **Delete** | Yes |
| Files that Calibre doesn't know: the same text | **Delete** | No |
| Files that Calibre doesn't know: the only copy | None here: add it in Calibre | |
| Folders without a book | **Delete**, with the cover and `metadata.opf` in it | Yes |
| The same file in several books | None here: remove one in Calibre | |
| Another title or author: only parts of names more or less | **Write Calibre's into the files**: the title and the authors of the record, as [Edit book tags](spec.md#media) writes them | Yes |
| Another title or author: the rest | The same | No |

What was found against a snapshot has no fix.

- **What is ticked, and no more.** The button says how many that is. A window then lists each file with what becomes of it, for titles and authors the old and the new ones, and nothing is done before the user says so there.
- **Nothing is gone for good.** What is deleted, and every file that a fix changes, as it was, goes to the Recycle Bin. Folders on the network and on removable drives have none: there the window says that it is for good, and nothing is ticked at first.
- **A book is changed as a whole or not at all.** The new file is made beside it under a name that the check passes over. It takes the book's name once it is whole, reads back with the change and has nothing wrong that the book hadn't.
- **A file that changed since the check is left alone**. So is one that was to be deleted, when the records name it by now or the file that it is a copy of isn't as it was, and one whose record has another title or other authors by now. The page says which, and why.
- **In the library only.** A path that leads out of it is refused, as in the check.
- A fix can be stopped between two files. One library is checked or fixed at a time.
- After a fix only its files are checked again, and the page shows what is left. To the next comparison with a snapshot they are changed files, so the page reminds of **Save snapshot**.
- A check that was stopped or broke off offers no fixes, and neither does one of a library whose database isn't whole: not everything in it is sure. Of a [copy](#a-copy) none are offered either.
- With *Check books* or *Edit book tags* turned off in System > Modules, the fixes that are theirs aren't offered.
- Calibre keeps the size of each file in its records, and may show the old one for a changed book.

**Why an identifier matters.** An EPUB has to have one. Readers and syncing services tell books by it, for the place where one stopped reading or for notes, and two books without one may be taken for the same. The new one is a random `urn:uuid:…`, and nothing else in the book changes.

**Why Calibre's title and authors, and not the file's.** The records are what the user has put in order, and the folders are named by them. Where the file is right, the record is corrected in Calibre, which also renames the folder.

## Snapshots

A snapshot is what the library was at a check: its books, and the path, size and hash of each file. It has no text of the books.

- **Save snapshot** is a button on the page, after a check that ran to its end. It isn't saved by itself: a library that is broken already would become the measure. Every snapshot is kept until the user deletes it, with **Snapshots…** on the card.
- They are in `mediadesk-snapshots`, beside the settings and never in the library, where the syncing would reach them. They are kept by the library's own id (`library_id` in the database), not by its folder, so that a library that was moved or restored is still known.
- The check compares with the last one; another can be chosen, and nothing is read again for that.

| Group | Weight | Meaning |
|---|---|---|
| **Gone** | Error | A file that the snapshot has isn't here, under any path |
| **Back after it was removed** | Warning | An earlier snapshot has it, the one compared with hasn't, and it is here now. It takes two snapshots |
| **Changed** | Warning | The same path, or the same format of the same book, with other contents. It says whether the record changed too: Calibre itself writes tags into files when it is asked to |
| **New** | | Here, and neither in the snapshot nor in an earlier one |

A file that is only under another path isn't a change: Calibre renames files when a title or an author changes.

## A copy

**Check a copy…** on the card takes a folder, such as one restored from a backup, and checks it in the same way without adding it. It is compared with the snapshots of the catalog's library when the ids agree. When they don't, the page says that it is another library and leaves the comparison out. No snapshot is saved of a copy.

## How it is made

- The comparing is in `media_core::calibre`, without Tauri, so that it is tested on libraries made up for it: a whole one, and one with each of the findings. A test takes the hash of every file before and after a check, and nothing may differ. After a fix only the chosen files may, and never `metadata.db`. Taking a file to the Recycle Bin is the app's, by way of Windows; the core is given it.
- The catalog is `catalogs/calibre.rs`. A catalog gets a second way to be connected, a folder in place of an address with a sign-in; what the services do on their servers isn't asked of it.
- `rusqlite` with SQLite built in reads the database. It is a new dependency.
- How long it takes depends on the disk: every book is read whole. A made-up library of 1,500 books and 2.8 GB took 8 seconds on a fast one. A book on the network is copied to a temporary folder as it is read, so that it isn't read from there a second time to look into it.

## Not in it

Changing the records, so also adding and removing books; a command in the console; checks and fixes on a schedule. Changes of the records could go through Calibre's own `calibredb` later; that is a task of its own.
