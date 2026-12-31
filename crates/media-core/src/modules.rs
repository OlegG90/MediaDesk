//! Modules: parts of the app that can be turned off in System > Modules. The
//! settings keep the ids of those that are off.

use serde::Serialize;

/// A module as the settings list it.
#[derive(Debug, PartialEq, Serialize)]
pub struct Module {
    pub id: String,
    pub label: &'static str,
    pub what: &'static str,
    /// The files it is for, in words. Empty for one that isn't about files.
    pub takes: &'static [&'static str],
    pub on: bool,
    /// Why it can't run on this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// Whether the module isn't among those that are `off`.
pub fn is_on(id: &str, off: &[String]) -> bool {
    !off.iter().any(|one| one == id)
}

/// Refuses a module that is `off`, by its name.
pub fn check(id: &str, label: &str, off: &[String]) -> Result<(), String> {
    if is_on(id, off) {
        Ok(())
    } else {
        Err(format!("{label} is turned off in System > Modules"))
    }
}
