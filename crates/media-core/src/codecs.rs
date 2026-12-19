//! Reading each file's codec and tags in the background, so a list can show and
//! search them without opening the files. The library keeps what was read.

use crate::library::{Content, Entry, Library};
use crate::media::has_tags;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;
use tokio::time::timeout;

/// How long one file may take; a share that went away can block for longer.
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// After this many failures in a row the files of a source that are read the
/// same way are left until the next scan: the source, or ffprobe, is missing.
const MAX_FAILURES: u32 = 3;

/// Reads one file. An answer is final, also one that there is no codec.
/// An error means the file can't be read now and is worth another try.
pub trait ReadContent: Fn(&Path) -> Result<Content, String> + Clone + Send + 'static {}

impl<F: Fn(&Path) -> Result<Content, String> + Clone + Send + 'static> ReadContent for F {}

/// Reads what the library lacks, now and after every scan, forever. Run
/// it as a background task.
pub async fn keep_read(library: &Library, read: impl ReadContent) {
    let mut scans = library.scans();
    let mut unread = HashSet::new();
    loop {
        scans.mark_unchanged();
        unread = read_missing(library, &read, &unread).await;
        if scans.changed().await.is_err() {
            return;
        }
    }
}

/// One pass over the unread files, one file at a time. Those in
/// `unread` failed the last time and go last, so they never hold up the rest.
/// Returns the keys of the files that failed now.
async fn read_missing(
    library: &Library,
    read: &impl ReadContent,
    unread: &HashSet<String>,
) -> HashSet<String> {
    let mut missing = library.unread();
    missing.sort_by_key(|entry| unread.contains(&entry.key));
    let mut still_unread = HashSet::new();
    let mut failures: HashMap<(String, bool), u32> = HashMap::new();
    for entry in missing {
        let failed = failures.entry((entry.source_id.clone(), has_tags(&entry.name))).or_default();
        if *failed >= MAX_FAILURES {
            if unread.contains(&entry.key) {
                still_unread.insert(entry.key);
            }
            continue;
        }
        match read_with_timeout(&entry, read).await {
            Some(content) => {
                *failed = 0;
                library.set_content(&entry, content);
            }
            None => {
                *failed += 1;
                still_unread.insert(entry.key);
            }
        }
    }
    library.save();
    still_unread
}

async fn read_with_timeout(entry: &Entry, read: &impl ReadContent) -> Option<Content> {
    let (path, read) = (entry.path.clone(), read.clone());
    let handle = tokio::task::spawn_blocking(move || read(&path));
    timeout(READ_TIMEOUT, handle).await.ok()?.ok()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::Desk;
    use crate::scanner;

    /// The text in a made-up file is its codec.
    fn read(path: &Path) -> Result<Content, String> {
        match std::fs::read_to_string(path).unwrap().as_str() {
            "busy" => Err("the file is in use".into()),
            "" => Ok(Content::default()),
            codec => Ok(Content { codec: Some(codec.into()), words: None }),
        }
    }

    #[tokio::test]
    async fn sound_files_are_read_without_what_videos_need() {
        let media = tempfile::tempdir().unwrap();
        for name in ["a.mkv", "b.mkv", "c.mkv", "d.mkv", "e.mp3"] {
            std::fs::write(media.path().join(name), "x").unwrap();
        }
        let app = tempfile::tempdir().unwrap();
        let desk = Desk::load(&app.path().join("mediadesk.json"));
        scanner::add_source(&desk, media.path().into()).await.unwrap();

        let read = |path: &Path| if has_tags(&path.to_string_lossy()) { Ok(Content { codec: Some("MP3".into()), words: Some("Song".into()) }) } else { Err("no ffprobe".into()) };
        read_missing(&desk.library, &read, &HashSet::new()).await;

        let song = desk.library.entries().pop().unwrap();
        assert_eq!((song.codec.as_deref(), song.words.as_deref()), (Some("MP3"), Some("Song")));
    }

    #[tokio::test]
    async fn reads_what_is_missing_and_retries_what_failed() {
        let media = tempfile::tempdir().unwrap();
        for (name, text) in [("a.mp4", "h264"), ("b.mp4", ""), ("c.mp4", "busy")] {
            std::fs::write(media.path().join(name), text).unwrap();
        }
        let app = tempfile::tempdir().unwrap();
        let state = app.path().join("mediadesk.json");
        let desk = Desk::load(&state);
        let library = &desk.library;
        scanner::add_source(&desk, media.path().into()).await.unwrap();
        assert_eq!(library.unread().len(), 3);

        let unread = read_missing(library, &read, &HashSet::new()).await;
        assert_eq!(unread, HashSet::from(["source-1:c.mp4".to_string()]));
        let codecs: Vec<_> = library.entries().into_iter().map(|e| e.codec).collect();
        assert_eq!(codecs, vec![Some("h264".into()), None, None]);
        let left: Vec<_> = library.unread().into_iter().map(|e| e.name).collect();
        assert_eq!(left, vec!["c.mp4"]);

        let reloaded = Desk::load(&state).library;
        assert_eq!(reloaded.entries()[0].codec.as_deref(), Some("h264"));
    }
}
