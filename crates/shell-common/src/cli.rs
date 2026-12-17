//! The command line of a section's own app.

use crate::{console, dialogs, QUIT};
use media_core::listing::Listing;
use media_core::media::MediaType;
use media_core::store;
use std::path::{Path, PathBuf};
use tauri::PackageInfo;

/// What the app was asked to do.
#[derive(Debug, PartialEq)]
enum Command {
    /// Open the window, and show the file in it if one is given.
    Open(Option<PathBuf>),
    /// Close the running copy.
    Quit,
    /// Print the library, as JSON or one path per line.
    PrintLibrary { json: bool },
    Help,
    Version,
    /// Bad arguments; the message says why.
    Invalid(String),
}

/// Does what the command line asks for without a window, and ends the process
/// then. Returns the file to show in the window, if one is given.
pub(crate) fn start(media_type: MediaType, app: &PackageInfo) -> Option<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let (text, code) = match parse(std::env::args().skip(1), &cwd) {
        Command::Quit | Command::Open(None) => return None,
        Command::Open(Some(file)) if file.is_file() => return Some(file),
        Command::Open(Some(file)) => (format!("There is no file {}", file.display()), 1),
        Command::PrintLibrary { json } => match Listing::read(&store::existing_state_file(media_type.app_name())) {
            Ok(listing) => (if json { listing.json() } else { listing.text() }, 0),
            Err(reason) => (reason, 1),
        },
        Command::Help => (usage(media_type, app), 0),
        Command::Version => (format!("{} {}", app.name, app.version), 0),
        Command::Invalid(reason) => (format!("{reason}\n\n{}", usage(media_type, app)), 2),
    };
    if !console::print(&text) {
        // Started from Explorer or a shortcut: nobody would see the text otherwise.
        dialogs::say(&app.name, &text, code != 0);
    }
    std::process::exit(code);
}

/// The file another start of the app asked for. `args` begin with the program.
pub(crate) fn file_of(args: Vec<String>, cwd: &Path) -> Option<PathBuf> {
    match parse(args.into_iter().skip(1), cwd) {
        Command::Open(file) => file,
        _ => None,
    }
}

/// Parses the arguments, without the program's name; a relative path starts at `cwd`.
fn parse(args: impl IntoIterator<Item = String>, cwd: &Path) -> Command {
    let mut file = None;
    let (mut print_library, mut json) = (false, false);
    for arg in args {
        match arg.as_str() {
            QUIT => return Command::Quit,
            "--help" | "-h" | "/?" => return Command::Help,
            "--version" | "-V" => return Command::Version,
            "--print-library" => print_library = true,
            "--json" => json = true,
            _ if arg.starts_with('-') => return Command::Invalid(format!("Unknown option {arg}")),
            _ if file.is_some() => return Command::Invalid("Show one file at a time".into()),
            _ => file = Some(cwd.join(arg)),
        }
    }
    match (print_library, json, file) {
        (true, json, None) => Command::PrintLibrary { json },
        (true, _, Some(_)) => Command::Invalid("--print-library takes no file".into()),
        (false, true, _) => Command::Invalid("--json goes with --print-library".into()),
        (false, false, file) => Command::Open(file),
    }
}

/// How to call the app.
fn usage(media_type: MediaType, app: &PackageInfo) -> String {
    let (name, exe) = (&app.name, media_type.app_name());
    format!(
        "\
Usage:
  {exe} [<file>]
  {exe} --print-library [--json]
  {exe} --quit
  {exe} --help | --version

Options:
  <file>             Show the file in the library, with its details
  --print-library    List the media files as last scanned; --json gives every file and detail
  --quit             Close the running {name}, also from the tray
  --help, -h         Show this help
  --version, -V      Show the version of {name}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Command {
        parse(args.iter().map(|arg| arg.to_string()), Path::new(r"C:\Films"))
    }

    #[test]
    fn a_file_is_looked_for_in_the_working_folder() {
        assert_eq!(run(&[]), Command::Open(None));
        assert_eq!(run(&["a b.mkv"]), Command::Open(Some(Path::new(r"C:\Films").join("a b.mkv"))));
        assert_eq!(file_of(vec!["vdesk.exe".into()], Path::new("")), None);
    }

    #[test]
    fn the_library_is_printed_as_text_or_json() {
        assert_eq!(run(&["--print-library"]), Command::PrintLibrary { json: false });
        assert_eq!(run(&["--json", "--print-library"]), Command::PrintLibrary { json: true });
    }

    #[test]
    fn mistakes_are_reported() {
        for args in [&["--json"][..], &["--nope"], &["a.mkv", "b.mkv"], &["--print-library", "a.mkv"]] {
            assert!(matches!(run(args), Command::Invalid(_)), "{args:?}");
        }
    }
}
