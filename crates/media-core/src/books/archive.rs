//! The zip that an EPUB is, and that an FB2 may be in.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// More than a text of a book takes: one that claims more isn't read into memory.
const MOST: u64 = 256 * 1024 * 1024;

/// Why something of a zip can't be had.
#[derive(Debug)]
pub(super) enum Trouble {
    /// The system couldn't read the file: that says nothing about the file.
    System(String),
    /// The file is broken.
    Broken(String),
}

impl Trouble {
    pub fn why(self) -> String {
        match self {
            Trouble::System(why) | Trouble::Broken(why) => why,
        }
    }
}

impl From<ZipError> for Trouble {
    fn from(error: ZipError) -> Self {
        match error {
            ZipError::Io(error) => error.into(),
            error => Trouble::Broken(error.to_string()),
        }
    }
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        // The system's own errors have a number.
        match error.raw_os_error() {
            Some(_) => Trouble::System(error.to_string()),
            None => Trouble::Broken(error.to_string()),
        }
    }
}

pub(super) struct Archive {
    zip: ZipArchive<BufReader<File>>,
    /// In the order of the zip's list.
    names: Vec<String>,
    places: HashMap<String, usize>,
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self, Trouble> {
        let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))?;
        let mut names = Vec::with_capacity(zip.len());
        for at in 0..zip.len() {
            let name = zip.name_for_index(at).transpose()?.unwrap_or_default().into_owned();
            // Some programs write UTF-8 without saying so. Only then the file's
            // own header is read, which takes a trip over the network.
            names.push(if name.is_ascii() {
                name
            } else {
                std::str::from_utf8(zip.by_index_raw(at)?.name_raw()).map_or(name, str::to_string)
            });
        }
        let places = names.iter().cloned().zip(0..).collect();
        Ok(Archive { zip, names, places })
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn has(&self, name: &str) -> bool {
        self.places.contains_key(name)
    }

    fn place(&self, name: &str) -> Option<usize> {
        self.places.get(name).copied()
    }

    /// What the file in it holds, or `None` when there is no such file.
    pub fn read(&mut self, name: &str) -> Option<Result<Vec<u8>, Trouble>> {
        let at = self.place(name)?;
        Some(self.read_at(at))
    }

    fn read_at(&mut self, at: usize) -> Result<Vec<u8>, Trouble> {
        let mut bytes = Vec::new();
        self.zip.by_index(at)?.take(MOST + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MOST {
            return Err(Trouble::Broken("it is too big for a text".into()));
        }
        Ok(bytes)
    }

    /// Reads the file at this place to its end, which compares its CRC.
    pub fn try_reading(&mut self, at: usize) -> Result<(), Trouble> {
        io::copy(&mut self.zip.by_index(at)?, &mut io::sink())?;
        Ok(())
    }

    /// Whether the file is the first one in the zip, and whether it is stored as it is.
    pub fn is_first_and_stored(&mut self, name: &str) -> Result<(bool, bool), Trouble> {
        let Some(at) = self.place(name) else { return Ok((false, false)) };
        let file = self.zip.by_index_raw(at)?;
        Ok((file.header_start() == 0, file.compression() == CompressionMethod::Stored))
    }

    /// Writes the zip anew to `to`, with other bytes in some of its files. All
    /// the others are copied as they are, without unpacking. `first`, if given,
    /// is put before all of them, and stored as it is.
    pub fn rewrite(&mut self, to: &Path, first: Option<(&str, &[u8])>, new: &BTreeMap<String, Vec<u8>>) -> Result<(), Trouble> {
        let mut out = ZipWriter::new(BufWriter::new(File::create(to)?));
        if let Some((name, bytes)) = first {
            out.start_file(name, SimpleFileOptions::default().compression_method(CompressionMethod::Stored))?;
            out.write_all(bytes)?;
        }
        for (at, name) in self.names.iter().enumerate() {
            if first.is_some_and(|(first, _)| first == name) {
                continue;
            }
            let file = self.zip.by_index_raw(at)?;
            if let Some(bytes) = new.get(name) {
                out.start_file(name, file.options().compression_method(CompressionMethod::Deflated))?;
                out.write_all(bytes)?;
            } else if name.ends_with('/') {
                out.add_directory(name, file.options())?;
            } else {
                out.raw_copy_file_rename(file, name)?;
            }
        }
        for (name, bytes) in new.iter().filter(|(name, _)| !self.has(name)) {
            out.start_file(name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated))?;
            out.write_all(bytes)?;
        }
        let file = out.finish()?.into_inner().map_err(|e| Trouble::from(e.into_error()))?;
        Ok(file.sync_all()?)
    }
}
