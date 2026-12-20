//! The databases the agent may search, as the settings keep them.

use serde::{Deserialize, Serialize};

/// Which way a database is asked.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Tvmaze,
    Tmdb,
    Omdb,
    MusicBrainz,
}

impl Kind {
    pub fn needs_key(self) -> bool {
        matches!(self, Kind::Tmdb | Kind::Omdb)
    }

    pub fn usual_url(self) -> &'static str {
        match self {
            Kind::Tvmaze => "https://api.tvmaze.com",
            Kind::Tmdb => "https://api.themoviedb.org/3",
            Kind::Omdb => "https://www.omdbapi.com",
            Kind::MusicBrainz => "https://musicbrainz.org/ws/2",
        }
    }

    /// What can be looked up there.
    pub fn holds(self) -> &'static str {
        match self {
            Kind::Tvmaze => "series",
            Kind::Tmdb | Kind::Omdb => "films and series",
            Kind::MusicBrainz => "music",
        }
    }
}

/// A database. Its name is how the model and the key refer to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Database {
    pub name: String,
    pub kind: Kind,
    pub url: String,
}

/// The databases until the user changes the list.
pub fn usual() -> Vec<Database> {
    let database = |name: &str, kind: Kind| Database { name: name.into(), kind, url: kind.usual_url().into() };
    vec![database("TVmaze", Kind::Tvmaze), database("TMDb", Kind::Tmdb), database("OMDb", Kind::Omdb), database("MusicBrainz", Kind::MusicBrainz)]
}
