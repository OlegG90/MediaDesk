//! Custom actions: user-defined commands run over a file.
//!
//! An action is a program plus an argument template. The template's
//! placeholders are replaced with parts of the file's path, then the template
//! is split into arguments on double-quote boundaries. The program runs
//! detached; Media Desk does not wait for it.

use crate::media::FileKind;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub id: String,
    pub name: String,
    /// The program to run (no placeholders).
    pub command: String,
    /// One string, split into arguments at run time; placeholders allowed.
    pub args: String,
    /// The kinds of files whose menu it is in; none means any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<FileKind>,
}

impl Action {
    /// Whether the two differ in nothing but their ids.
    pub(crate) fn does_same(&self, other: &Action) -> bool {
        (&self.name, &self.command, &self.args, &self.kinds) == (&other.name, &other.command, &other.args, &other.kinds)
    }
}

/// Splits a command line into arguments, honoring double quotes.
pub fn split_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for c in input.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

/// Replaces the path placeholders in a template: `%f` full path, `%d` directory,
/// `%p` parent folder name, `%n` stem, `%e` extension, `%b` file name.
fn substitute(template: &str, path: &Path) -> String {
    let full = path.to_string_lossy();
    let dir = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let base = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    template
        .replace("%f", &full)
        .replace("%d", &dir)
        .replace("%p", &parent)
        .replace("%n", &stem)
        .replace("%e", &ext)
        .replace("%b", &base)
}

/// Runs the action over `path`, replacing placeholders and splitting `args`.
pub fn run(action: &Action, path: &Path) -> Result<(), String> {
    let args = split_args(&substitute(&action.args, path));
    Command::new(&action.command)
        .args(&args)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", action.command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_honors_quotes() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(split_args("a b c"), vec!["a", "b", "c"]);
        assert_eq!(split_args("--rename \"%f\""), vec!["--rename", "%f"]);
        assert_eq!(split_args("a \"b c\" d"), vec!["a", "b c", "d"]);
    }

    #[test]
    fn an_action_without_kinds_is_for_any_file() {
        let old = r#"{"id":"action-1","name":"Tag","command":"t","args":"%f"}"#;
        let action: Action = serde_json::from_str(old).unwrap();
        assert!(action.kinds.is_empty());
        assert_eq!(serde_json::to_string(&action).unwrap(), old);
        let action = Action { kinds: vec![FileKind::Video, FileKind::Book], ..action };
        let kept = serde_json::to_string(&action).unwrap();
        assert!(kept.ends_with(r#""kinds":["video","book"]}"#), "{kept}");
        assert_eq!(serde_json::from_str::<Action>(&kept).unwrap(), action);
    }

    #[test]
    fn substitute_replaces_placeholders() {
        let path = Path::new(r"C:\Videos\Show\movie.mkv");
        assert_eq!(substitute("%f", path), r"C:\Videos\Show\movie.mkv");
        assert_eq!(substitute("%d", path), r"C:\Videos\Show");
        assert_eq!(substitute("%p", path), "Show");
        assert_eq!(substitute("%n", path), "movie");
        assert_eq!(substitute("%e", path), "mkv");
        assert_eq!(substitute("%b", path), "movie.mkv");
    }

    #[test]
    fn placeholders_do_not_clash() {
        let path = Path::new(r"C:\x\y.mkv");
        assert_eq!(substitute("%f%n", path), r"C:\x\y.mkvy");
    }
}
