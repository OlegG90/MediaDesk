//! Reading each file's codec in the background, so a list can show it without
//! opening the files. The library keeps what was read.

use crate::library::{Entry, Library};
use crate::media::MediaType;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;
use tokio::time::timeout;

/// How long one file may take; a share that went away can block for longer.
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// After this many failures in a row a source is left until the next scan.
const MAX_FAILURES: u32 = 3;

/// Reads one file's codec. `Ok(None)` is final: the file has no codec to show.
/// An error means the file can't be read now and is worth another try.
pub type ReadCodec = fn(&Path) -> Result<Option<String>, String>;

/// Reads the codecs the library lacks for one media type, now and after every
/// scan, forever. Run it as a background task.
pub async fn keep_read(library: &Library, media_type: MediaType, read: ReadCodec) {
    let mut scans = library.scans();
    let mut unread = HashSet::new();
    loop {
        scans.mark_unchanged();
        unread = read_missing(library, media_type, read, &unread).await;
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
    media_type: MediaType,
    read: ReadCodec,
    unread: &HashSet<String>,
) -> HashSet<String> {
    let mut missing = library.without_codec(media_type);
    missing.sort_by_key(|entry| unread.contains(&entry.key));
    let mut still_unread = HashSet::new();
    let mut failures: HashMap<String, u32> = HashMap::new();
    for entry in missing {
        let failed = failures.entry(entry.source_id.clone()).or_default();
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

async fn read_with_timeout(entry: &Entry, read: ReadCodec) -> Option<Option<String>> {
    let path = entry.path.clone();
    let handle = tokio::task::spawn_blocking(move || read(&path));
    timeout(READ_TIMEOUT, handle).await.ok()?.ok()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner;
    use crate::store::Store;

    fn read(path: &Path) -> Result<Option<String>, String> {
        match std::fs::read_to_string(path).unwrap().as_str() {
            "busy" => Err("the file is in use".into()),
            "" => Ok(None),
            codec => Ok(Some(codec.into())),
        }
    }

    #[tokio::test]
    async fn reads_what_is_missing_and_retries_what_failed() {
        let media = tempfile::tempdir().unwrap();
        for (name, text) in [("a.mp4", "h264"), ("b.mp4", ""), ("c.mp4", "busy")] {
            std::fs::write(media.path().join(name), text).unwrap();
        }
        let app = tempfile::tempdir().unwrap();
        let store = Store::load(app.path().join("app.json"));
        let library = Library::load(app.path().join("cache/library.json"));
        scanner::add_source(&store, &library, MediaType::Video, media.path().into()).await.unwrap();
        assert_eq!(library.without_codec(MediaType::Video).len(), 3);

        let unread = read_missing(&library, MediaType::Video, read, &HashSet::new()).await;
        assert_eq!(unread, HashSet::from(["source-1:c.mp4".to_string()]));
        let codecs: Vec<_> = library.entries(MediaType::Video).into_iter().map(|e| e.codec).collect();
        assert_eq!(codecs, vec![Some("h264".into()), None, None]);
        let left: Vec<_> = library.without_codec(MediaType::Video).into_iter().map(|e| e.name).collect();
        assert_eq!(left, vec!["c.mp4"]);

        let reloaded = Library::load(app.path().join("cache/library.json"));
        assert_eq!(reloaded.entries(MediaType::Video)[0].codec.as_deref(), Some("h264"));
    }
}
