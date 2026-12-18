//! Reading each file's codec in the background, so a list can show it without
//! opening the files. The library keeps what was read.

use crate::library::{Entry, Library};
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

/// Reads one file's codec. `Ok(None)` is final: the file has no codec to show.
/// An error means the file can't be read now and is worth another try.
pub trait ReadCodec: Fn(&Path) -> Result<Option<String>, String> + Clone + Send + 'static {}

impl<F: Fn(&Path) -> Result<Option<String>, String> + Clone + Send + 'static> ReadCodec for F {}

/// Reads the codecs the library lacks, now and after every scan, forever. Run
/// it as a background task.
pub async fn keep_read(library: &Library, read: impl ReadCodec) {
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

/// One pass over the files without a codec, one file at a time. Those in
/// `unread` failed the last time and go last, so they never hold up the rest.
/// Returns the keys of the files that failed now.
async fn read_missing(
    library: &Library,
    read: &impl ReadCodec,
    unread: &HashSet<String>,
) -> HashSet<String> {
    let mut missing = library.without_codec();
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
            Some(codec) => {
                *failed = 0;
                library.set_codec(&entry, codec);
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

async fn read_with_timeout(entry: &Entry, read: &impl ReadCodec) -> Option<Option<String>> {
    let (path, read) = (entry.path.clone(), read.clone());
    let handle = tokio::task::spawn_blocking(move || read(&path));
    timeout(READ_TIMEOUT, handle).await.ok()?.ok()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::Desk;
    use crate::scanner;

    fn read(path: &Path) -> Result<Option<String>, String> {
        match std::fs::read_to_string(path).unwrap().as_str() {
            "busy" => Err("the file is in use".into()),
            "" => Ok(None),
            codec => Ok(Some(codec.into())),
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

        let read = |path: &Path| if has_tags(&path.to_string_lossy()) { Ok(Some("MP3".into())) } else { Err("no ffprobe".into()) };
        read_missing(&desk.library, &read, &HashSet::new()).await;

        assert_eq!(desk.library.entries().last().unwrap().codec.as_deref(), Some("MP3"));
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
        assert_eq!(library.without_codec().len(), 3);

        let unread = read_missing(library, &read, &HashSet::new()).await;
        assert_eq!(unread, HashSet::from(["source-1:c.mp4".to_string()]));
        let codecs: Vec<_> = library.entries().into_iter().map(|e| e.codec).collect();
        assert_eq!(codecs, vec![Some("h264".into()), None, None]);
        let left: Vec<_> = library.without_codec().into_iter().map(|e| e.name).collect();
        assert_eq!(left, vec!["c.mp4"]);

        let reloaded = Desk::load(&state).library;
        assert_eq!(reloaded.entries()[0].codec.as_deref(), Some("h264"));
    }
}
