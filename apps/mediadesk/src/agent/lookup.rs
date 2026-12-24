//! Searches in the databases of films, series and music from the settings. Media Desk makes
//! the requests itself: neither Pi nor the model sees a key.

use media_core::lookups::{Database, Kind};
use media_core::settings::Settings;
use media_core::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(15);
const MOST_BYTES: u64 = 5 * 1024 * 1024;
const CANDIDATES: usize = 5;
const CAST: usize = 10;
/// How many times MusicBrainz is asked again when it has too much to do.
const BUSY: u32 = 3;
/// The service the keys are kept under in Windows Credential Manager.
const KEYS: &str = "Media Desk lookup";
/// Where MediaHub kept them: a key not set again since is still there.
const OLD_KEYS: &str = "MediaHub lookup";

/// A database as the settings page shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DatabaseInfo {
    #[serde(flatten)]
    database: Database,
    needs_key: bool,
    has_key: bool,
}

impl DatabaseInfo {
    fn is_ready(&self) -> bool {
        self.has_key || !self.needs_key
    }
}

pub(crate) fn databases(store: &Store<Settings>) -> Vec<DatabaseInfo> {
    let info = |database: Database| DatabaseInfo {
        needs_key: database.kind.needs_key(),
        has_key: database.kind.needs_key() && key(&database.name).is_some(),
        database,
    };
    store.read(Settings::databases).into_iter().map(info).collect()
}

/// The names of the databases that can be asked.
pub(crate) fn ready(store: &Store<Settings>) -> Vec<String> {
    databases(store).into_iter().filter(DatabaseInfo::is_ready).map(|info| info.database.name).collect()
}

/// The same for the agent, with what each is for.
pub(crate) fn described(store: &Store<Settings>) -> Value {
    let ready = databases(store).into_iter().filter(DatabaseInfo::is_ready);
    ready.map(|info| json!({ "name": info.database.name, "for": info.database.kind.holds() })).collect()
}

/// Adds a database; an empty `url` means the usual one.
pub(crate) fn add(store: &Store<Settings>, name: &str, kind: Kind, url: &str) -> Result<(), String> {
    let (name, url) = (name.trim(), url.trim().trim_end_matches('/'));
    let url = if url.is_empty() { kind.usual_url() } else { url };
    if name.is_empty() {
        return Err("the database needs a name".into());
    }
    if !is_safe(url) {
        return Err("the address has to start with https://".into());
    }
    let mut databases = store.read(Settings::databases);
    if databases.iter().any(|database| database.name.eq_ignore_ascii_case(name)) {
        return Err(format!("there is a database {name} already"));
    }
    databases.push(Database { name: name.into(), kind, url: url.into() });
    store.change(|s| s.lookups = Some(databases))
}

/// Whether a key sent there can't be read on the way: by HTTPS, or within this computer.
fn is_safe(url: &str) -> bool {
    let here = |rest: &str| {
        let host = rest.split(['/', ':', '?', '#']).next().unwrap_or_default();
        ["localhost", "127.0.0.1"].contains(&host) && !rest.contains('@')
    };
    url.starts_with("https://") || url.strip_prefix("http://").is_some_and(here)
}

/// Removes a database with its key.
pub(crate) fn remove(store: &Store<Settings>, name: &str) -> Result<(), String> {
    set_key(name, "")?;
    let mut databases = store.read(Settings::databases);
    databases.retain(|database| database.name != name);
    store.change(|s| s.lookups = Some(databases))
}

fn key(name: &str) -> Option<String> {
    [KEYS, OLD_KEYS].iter().find_map(|service| keyring::Entry::new(service, name).ok()?.get_password().ok())
}

/// Keeps the key of a database in Windows Credential Manager; an empty one is
/// removed, from where MediaHub kept it too.
pub(crate) fn set_key(name: &str, key: &str) -> Result<(), String> {
    let entry = |service: &str| keyring::Entry::new(service, name).map_err(|e| e.to_string());
    let done = |result: keyring::Result<()>| match result {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("the key can't be kept: {e}")),
    };
    match key.trim() {
        "" => [KEYS, OLD_KEYS].iter().try_for_each(|service| done(entry(service)?.delete_credential())),
        key => done(entry(KEYS)?.set_password(key)),
    }
}

/// What the model asks for.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Ask {
    database: String,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    year: Option<u32>,
    #[serde(default)]
    kind: Option<Media>,
    #[serde(default)]
    season: Option<u32>,
    #[serde(default)]
    language: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Media {
    Film,
    Series,
    Album,
    Track,
}

/// Answers the model's question, or says why not. Blocks while it waits for the network.
pub(crate) fn run(store: &Store<Settings>, ask: &Ask) -> Result<Value, String> {
    let databases = store.read(Settings::databases);
    let Some(database) = databases.iter().find(|database| database.name.eq_ignore_ascii_case(ask.database.trim())) else {
        return Err(format!("there is no database {}; there are: {}", ask.database, ready(store).join(", ")));
    };
    let key = key(&database.name);
    if key.is_none() && database.kind.needs_key() {
        return Err(format!("{} has no key in Media Desk's settings; there are: {}", database.name, ready(store).join(", ")));
    }
    answer(database.kind, ask, &|path, query| get(database, key.as_deref(), path, query))
}

type Query<'a> = &'a [(&'a str, String)];
/// Reads a path of the database as JSON.
type Get<'a> = &'a dyn Fn(&str, Query) -> Result<Value, String>;

fn answer(kind: Kind, ask: &Ask, get: Get) -> Result<Value, String> {
    let id = ask.id.as_deref().map(str::trim).filter(|id| !id.is_empty());
    let query = ask.query.as_deref().map(str::trim).filter(|query| !query.is_empty());
    let is_music = matches!(ask.kind, Some(Media::Album | Media::Track));
    if ask.kind.is_some() && is_music != (kind == Kind::MusicBrainz) {
        return Err(format!("this database is for {}", kind.holds()));
    }
    match (id, query) {
        (Some(id), _) => {
            let mut found = match kind {
                Kind::Tvmaze => tvmaze::details(number(id)?, get),
                Kind::Tmdb => tmdb::details(id, ask, get),
                Kind::Omdb => omdb::details(id, get),
                Kind::MusicBrainz => musicbrainz::details(id, get),
            }?;
            if let Some(season) = ask.season {
                found["episodes"] = episodes(kind, id, season, ask, get)?;
            }
            Ok(found)
        }
        (None, Some(query)) => {
            let mut found = match kind {
                Kind::Tvmaze => tvmaze::search(query, get),
                Kind::Tmdb => tmdb::search(query, ask, get),
                Kind::Omdb => omdb::search(query, ask, get),
                Kind::MusicBrainz => musicbrainz::search(query, ask, get),
            }?;
            // The database's own order, with the right year first.
            found.sort_by_key(|one| ask.year.is_some() && one["year"].as_u64() != ask.year.map(u64::from));
            found.truncate(CANDIDATES);
            let mut answer = json!({ "candidates": found });
            if let (Some(season), Some(id)) = (ask.season, found.first().and_then(|best| best["id"].as_str())) {
                answer["episodesOf"] = json!(id);
                // The best candidate may be the wrong one: the others stay.
                answer["episodes"] = episodes(kind, id, season, ask, get).unwrap_or_else(|why| json!({ "error": why }));
            }
            Ok(answer)
        }
        (None, None) => Err("a lookup needs a query or an id".into()),
    }
}

/// The episodes of a season, numbered as the database does.
fn episodes(kind: Kind, id: &str, season: u32, ask: &Ask, get: Get) -> Result<Value, String> {
    match kind {
        Kind::Tvmaze => tvmaze::episodes(number(id)?, season, get),
        Kind::Tmdb => tmdb::episodes(id, season, ask, get),
        Kind::Omdb => omdb::episodes(id, season, get),
        Kind::MusicBrainz => Err("music has no seasons".into()),
    }
}

/// An id goes into an address: only a number may.
fn number(id: &str) -> Result<u64, String> {
    id.parse().map_err(|_| format!("{id} is not an id of this database"))
}

/// The year a date like `2018-06-06` begins with.
fn year(date: &Value) -> Option<u64> {
    date.as_str()?.get(..4)?.parse().ok()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn names(people: &Value, name: impl Fn(&Value) -> &Value) -> Vec<Value> {
    list(people).take(CAST).map(|one| name(one).clone()).collect()
}

/// tvmaze.com: series only, no key.
mod tvmaze {
    use super::{json, list, names, year, Get, Value};

    fn candidate(show: &Value) -> Value {
        json!({
            "id": show["id"].to_string(), "kind": "series", "title": show["name"],
            "year": year(&show["premiered"]), "plot": text(&show["summary"]),
        })
    }

    pub(super) fn search(query: &str, get: Get) -> Result<Vec<Value>, String> {
        Ok(list(&get("/search/shows", &[("q", query.into())])?).map(|found| candidate(&found["show"])).collect())
    }

    pub(super) fn details(id: u64, get: Get) -> Result<Value, String> {
        let show = get(&format!("/shows/{id}"), &[("embed", "cast".into())])?;
        let mut found = candidate(&show);
        found["genres"] = show["genres"].clone();
        found["countries"] = json!([&show["network"]["country"]["name"], &show["webChannel"]["country"]["name"]]);
        found["cast"] = json!(names(&show["_embedded"]["cast"], |one| &one["person"]["name"]));
        Ok(found)
    }

    pub(super) fn episodes(id: u64, season: u32, get: Get) -> Result<Value, String> {
        let all = get(&format!("/shows/{id}/episodes"), &[])?;
        let of_season = list(&all).filter(|one| one["season"].as_u64() == Some(season.into()));
        Ok(of_season.map(|one| json!({ "episode": one["number"], "name": one["name"] })).collect())
    }

    /// The text of a summary without its tags.
    fn text(html: &Value) -> String {
        let mut in_tag = false;
        let visible = html.as_str().unwrap_or_default().chars().filter(|&c| {
            let shown = !in_tag && c != '<';
            in_tag = c == '<' || (in_tag && c != '>');
            shown
        });
        visible.collect()
    }
}

/// themoviedb.org. An id is like `tv/71790`, as films and series are numbered apart.
mod tmdb {
    use super::{json, list, names, year, Ask, Get, Media, Value};

    fn language(ask: &Ask) -> Vec<(&'static str, String)> {
        ask.language.iter().map(|language| ("language", language.clone())).collect()
    }

    fn candidate(found: &Value, kind: &str) -> Value {
        let (title, original, date) = match kind {
            "tv" => ("name", "original_name", "first_air_date"),
            _ => ("title", "original_title", "release_date"),
        };
        json!({
            "id": format!("{kind}/{}", found["id"]), "kind": if kind == "tv" { "series" } else { "film" },
            "title": found[title], "originalTitle": found[original], "year": year(&found[date]), "plot": found["overview"],
        })
    }

    pub(super) fn search(query: &str, ask: &Ask, get: Get) -> Result<Vec<Value>, String> {
        let kind = match ask.kind {
            Some(Media::Film) => "movie",
            Some(Media::Series) => "tv",
            _ if ask.season.is_some() => "tv",
            _ => "multi",
        };
        let mut params = language(ask);
        params.push(("query", query.into()));
        let found = get(&format!("/search/{kind}"), &params)?;
        let of_kind = list(&found["results"]).filter_map(|one| match (kind, one["media_type"].as_str()) {
            ("multi", Some(kind @ ("movie" | "tv"))) => Some(candidate(one, kind)),
            ("multi", _) => None,
            _ => Some(candidate(one, kind)),
        });
        Ok(of_kind.collect())
    }

    /// The id if it is one: it goes into an address.
    fn checked(id: &str) -> Result<(&str, u64), String> {
        let parts = id.split_once('/').filter(|(kind, _)| ["movie", "tv"].contains(kind));
        let parts = parts.and_then(|(kind, number)| Some((kind, number.parse().ok()?)));
        parts.ok_or_else(|| format!("{id} is not an id of this database"))
    }

    pub(super) fn details(id: &str, ask: &Ask, get: Get) -> Result<Value, String> {
        let (kind, number) = checked(id)?;
        let mut params = language(ask);
        params.push(("append_to_response", "credits".into()));
        let found = get(&format!("/{kind}/{number}"), &params)?;
        let mut details = candidate(&found, kind);
        details["genres"] = json!(names(&found["genres"], |one| &one["name"]));
        details["countries"] = json!(names(&found["production_countries"], |one| &one["name"]));
        details["cast"] = json!(names(&found["credits"]["cast"], |one| &one["name"]));
        Ok(details)
    }

    pub(super) fn episodes(id: &str, season: u32, ask: &Ask, get: Get) -> Result<Value, String> {
        let ("tv", number) = checked(id)? else { return Err(format!("{id} is a film")) };
        let found = get(&format!("/tv/{number}/season/{season}"), &language(ask))?;
        Ok(list(&found["episodes"]).map(|one| json!({ "episode": one["episode_number"], "name": one["name"] })).collect())
    }
}

/// omdbapi.com. It answers 200 also when it found nothing, and says so in `Error`.
mod omdb {
    use super::{json, list, year, Ask, Get, Media, Value};

    fn candidate(found: &Value) -> Value {
        json!({
            "id": found["imdbID"], "kind": if found["Type"] == "series" { "series" } else { "film" },
            "title": found["Title"], "year": year(&found["Year"]),
        })
    }

    fn checked(id: &str) -> Result<String, String> {
        let digits = id.strip_prefix("tt").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        digits.map(|_| id.to_string()).ok_or_else(|| format!("{id} is not an id of this database"))
    }

    fn found(answer: Value) -> Result<Value, String> {
        match answer["Error"].as_str() {
            Some(error) => Err(error.to_string()),
            None => Ok(answer),
        }
    }

    pub(super) fn search(query: &str, ask: &Ask, get: Get) -> Result<Vec<Value>, String> {
        let mut params = vec![("s", query.to_string())];
        match ask.kind {
            Some(Media::Film) => params.push(("type", "movie".into())),
            Some(Media::Series) => params.push(("type", "series".into())),
            _ if ask.season.is_some() => params.push(("type", "series".into())),
            _ => {}
        }
        let answer = get("/", &params)?;
        if answer["Error"].as_str().is_some_and(|error| error.contains("not found")) {
            return Ok(Vec::new());
        }
        let is_video = |one: &&Value| one["Type"] == "movie" || one["Type"] == "series";
        Ok(list(&found(answer)?["Search"]).filter(is_video).map(candidate).collect())
    }

    pub(super) fn details(id: &str, get: Get) -> Result<Value, String> {
        let all = found(get("/", &[("i", checked(id)?)])?)?;
        let mut details = candidate(&all);
        for (ours, theirs) in [("plot", "Plot"), ("genres", "Genre"), ("countries", "Country"), ("cast", "Actors")] {
            details[ours] = all[theirs].clone();
        }
        Ok(details)
    }

    pub(super) fn episodes(id: &str, season: u32, get: Get) -> Result<Value, String> {
        let all = found(get("/", &[("i", checked(id)?), ("Season", season.to_string())])?)?;
        let number = |one: &Value| one["Episode"].as_str().and_then(|n| n.parse::<u32>().ok());
        Ok(list(&all["Episodes"]).map(|one| json!({ "episode": number(one), "name": one["Title"] })).collect())
    }
}

/// musicbrainz.org: no key. The id is that of a release, one edition of an album.
mod musicbrainz {
    use super::{json, list, year, Ask, Get, Media, Value};
    use std::collections::HashSet;

    /// Many are found: an album has a release for each country and year.
    const FOUND: &str = "25";
    const ALBUMS: usize = 3;

    /// The words for the search, without the signs that mean something to it.
    fn words(text: &str) -> Result<String, String> {
        let plain: String = text.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        // Nor are AND, OR and NOT words there, unless they are small.
        let words = plain.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        if words.is_empty() { Err(format!("{text} has no words to search for")) } else { Ok(words) }
    }

    /// The artists as the cover names them, such as "A feat. B".
    fn artist(of: &Value) -> String {
        let part = |one: &Value| format!("{}{}", one["name"].as_str().unwrap_or_default(), one["joinphrase"].as_str().unwrap_or_default());
        list(&of["artist-credit"]).map(part).collect()
    }

    /// What the release is besides an album, such as `Live` or `Compilation`.
    fn kinds(release: &Value) -> Vec<&str> {
        list(&release["release-group"]["secondary-types"]).filter_map(Value::as_str).collect()
    }

    /// The releases that fit the search first, then those of the year asked for, and
    /// of those the usual: official ones, then those that are nothing but an album.
    fn order(release: &Value, wanted: Option<u32>) -> (bool, bool, bool, bool) {
        const FITS: u64 = 90;
        let fits = release["score"].as_u64().is_none_or(|score| score >= FITS);
        let other_year = wanted.is_some() && year(&release["date"]) != wanted.map(u64::from);
        (!fits, other_year, release["status"] != "Official", !kinds(release).is_empty())
    }

    pub(super) fn search(query: &str, ask: &Ask, get: Get) -> Result<Vec<Value>, String> {
        let is_track = ask.kind == Some(Media::Track);
        let what = if is_track { "recording" } else { "release" };
        let mut search = format!("{what}:({})", words(query)?);
        if let Some(artist) = ask.artist.as_deref().filter(|artist| !artist.trim().is_empty()) {
            search.push_str(&format!(" AND artist:({})", words(artist)?));
        }
        let found = get(&format!("/{what}"), &[("query", search), ("limit", FOUND.into()), ("fmt", "json".into())])?;
        Ok(if is_track { tracks(&found["recordings"], ask.year) } else { albums(&found["releases"], ask.year) })
    }

    /// One release for each album and number of tracks.
    fn albums(found: &Value, wanted: Option<u32>) -> Vec<Value> {
        let mut releases: Vec<_> = list(found).collect();
        releases.sort_by_key(|release| order(release, wanted));
        let mut seen = HashSet::new();
        releases.retain(|release| seen.insert((release["release-group"]["id"].to_string(), release["track-count"].as_u64())));
        let album = |release: &Value| {
            json!({
                "id": release["id"], "kind": "album", "title": release["title"], "artist": artist(release),
                "year": year(&release["date"]), "tracks": release["track-count"], "also": kinds(release),
            })
        };
        releases.into_iter().map(album).collect()
    }

    /// One recording for each title and artist, with the albums it is on.
    fn tracks(found: &Value, wanted: Option<u32>) -> Vec<Value> {
        let mut seen = HashSet::new();
        let first = list(found).filter(|one| seen.insert((one["title"].to_string().to_lowercase(), artist(one).to_lowercase())));
        let track = |one: &Value| {
            let mut on: Vec<_> = list(&one["releases"]).collect();
            on.sort_by_key(|release| order(release, wanted));
            let album = |release: &&Value| {
                let disc = &release["media"][0];
                // On vinyl it is like A1.
                let number = disc["track"][0]["number"].as_str().and_then(|number| number.parse::<u32>().ok());
                json!({
                    "id": release["id"], "title": release["title"], "year": year(&release["date"]),
                    "disc": disc["position"], "track": number, "also": kinds(release),
                })
            };
            json!({
                "kind": "track", "title": one["title"], "artist": artist(one), "year": year(&one["first-release-date"]),
                "seconds": seconds(one), "albums": on.iter().take(ALBUMS).map(album).collect::<Vec<_>>(),
            })
        };
        first.map(track).collect()
    }

    fn seconds(of: &Value) -> Option<u64> {
        of["length"].as_u64().map(|milliseconds| milliseconds / 1000)
    }

    /// The id if it is one: it goes into an address.
    fn checked(id: &str) -> Result<&str, String> {
        let is_id = id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        is_id.then_some(id).ok_or_else(|| format!("{id} is not an id of an album here"))
    }

    /// The album with its tracks.
    pub(super) fn details(id: &str, get: Get) -> Result<Value, String> {
        let path = format!("/release/{}", checked(id)?);
        let release = get(&path, &[("inc", "recordings artist-credits".into()), ("fmt", "json".into())])?;
        let of_album = artist(&release);
        let mut tracks = Vec::new();
        for disc in list(&release["media"]) {
            for one in list(&disc["tracks"]) {
                let mut track = json!({
                    "disc": disc["position"], "track": one["position"], "title": one["title"], "seconds": seconds(one),
                });
                let artist = artist(one);
                if artist != of_album {
                    track["artist"] = json!(artist);
                }
                tracks.push(track);
            }
        }
        let year = year(&release["date"]);
        Ok(json!({ "id": id, "kind": "album", "title": release["title"], "artist": of_album, "year": year, "tracks": tracks }))
    }
}

/// When MusicBrainz was last asked. It wants a second between the requests.
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Waits until MusicBrainz may be asked again; `busy` is how many times it said
/// that it has too much to do.
fn wait_for_turn(busy: u32) {
    let pause = Duration::from_millis(1100) * 2u32.pow(busy);
    // Held while waiting: the others stand in line behind this one.
    let mut asked = ASKED.lock().unwrap();
    if let Some(left) = asked.and_then(|asked| pause.checked_sub(asked.elapsed())) {
        std::thread::sleep(left);
    }
    *asked = Some(Instant::now());
}

/// Reads JSON from the database. What went wrong is told without the address:
/// the key may be in it.
fn get(database: &Database, key: Option<&str>, path: &str, query: Query) -> Result<Value, String> {
    let name = &database.name;
    let config = ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false);
    let agent: ureq::Agent = config.build().into();
    let call = || {
        let mut request = agent.get(format!("{}{path}", database.url)).header("Accept", "application/json");
        for (parameter, value) in query {
            request = request.query(parameter, value);
        }
        request = match (database.kind, key) {
            // TMDb has long tokens, and short keys of the older kind.
            (Kind::Tmdb, Some(key)) if key.len() > 40 => request.header("Authorization", format!("Bearer {key}")),
            (Kind::Tmdb, Some(key)) => request.query("api_key", key),
            (Kind::Omdb, Some(key)) => request.query("apikey", key),
            // It turns away programs that don't say what they are.
            (Kind::MusicBrainz, _) => request.header("User-Agent", concat!("MediaDesk/", env!("CARGO_PKG_VERSION"))),
            _ => request,
        };
        request.call().map_err(|e| match e {
            ureq::Error::Timeout(_) => format!("{name} did not answer in time"),
            _ => format!("{name} can't be reached"),
        })
    };
    let mut response = if database.kind == Kind::MusicBrainz {
        let mut busy = 0;
        loop {
            wait_for_turn(busy);
            let response = call()?;
            if response.status().as_u16() != 503 || busy == BUSY {
                break response;
            }
            busy += 1;
        }
    } else {
        call()?
    };
    match response.status().as_u16() {
        200 => {}
        401 | 403 if database.kind.needs_key() => return Err(format!("{name} refused the key")),
        404 => return Err(format!("{name} has nothing there")),
        429 | 503 => return Err(format!("{name} has too much to do now; try again later")),
        status => return Err(format!("{name} answered with the error {status}")),
    }
    let body = response.body_mut().with_config().limit(MOST_BYTES).read_to_vec();
    let json = body.ok().and_then(|body| serde_json::from_slice(&body).ok());
    json.ok_or_else(|| format!("{name} sent something that can't be read"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(value: Value) -> Ask {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn finds_a_series_and_its_season_in_tvmaze() {
        let get = |path: &str, _: Query| match path {
            "/search/shows" => Ok(json!([
                { "show": { "id": 1, "name": "Condor", "premiered": "1999-01-01", "summary": null } },
                { "show": { "id": 2, "name": "Condor", "premiered": "2018-06-06", "summary": "<p>A <b>CIA</b> analyst</p>" } },
            ])),
            "/shows/2/episodes" => Ok(json!([
                { "season": 1, "number": 1, "name": "What Loneliness" }, { "season": 2, "number": 1, "name": "Exile" },
            ])),
            _ => Err(path.into()),
        };
        let found = answer(Kind::Tvmaze, &ask(json!({ "database": "x", "query": "condor", "year": 2018, "season": 1 })), &get).unwrap();
        assert_eq!(found["candidates"][0]["plot"], "A CIA analyst");
        assert_eq!(found["episodesOf"], "2");
        assert_eq!(found["episodes"], json!([{ "episode": 1, "name": "What Loneliness" }]));
    }

    #[test]
    fn tells_films_from_series_in_tmdb() {
        let get = |path: &str, _: Query| match path {
            "/search/multi" => Ok(json!({ "results": [
                { "media_type": "person", "id": 3, "name": "Someone" },
                { "media_type": "movie", "id": 7, "title": "Dusk", "release_date": "2019-01-02", "overview": "Night falls" },
            ] })),
            "/movie/7" => Ok(json!({ "id": 7, "title": "Dusk", "release_date": "", "credits": { "cast": [{ "name": "A" }] } })),
            _ => Err(path.into()),
        };
        let found = answer(Kind::Tmdb, &ask(json!({ "database": "x", "query": "dusk" })), &get).unwrap();
        assert_eq!(found["candidates"].as_array().unwrap().len(), 1);
        assert_eq!((&found["candidates"][0]["id"], &found["candidates"][0]["year"]), (&json!("movie/7"), &json!(2019)));
        let found = answer(Kind::Tmdb, &ask(json!({ "database": "x", "id": "movie/7" })), &get).unwrap();
        assert_eq!((&found["cast"], &found["year"]), (&json!(["A"]), &Value::Null));
    }

    #[test]
    fn nothing_found_in_omdb_is_no_error_but_a_bad_key_is() {
        let says = |error: &'static str| move |_: &str, _: Query| Ok(json!({ "Response": "False", "Error": error }));
        let ask = ask(json!({ "database": "x", "query": "dusk" }));
        assert_eq!(answer(Kind::Omdb, &ask, &says("Movie not found!")).unwrap()["candidates"], json!([]));
        assert!(answer(Kind::Omdb, &ask, &says("Invalid API key!")).is_err());
    }

    #[test]
    fn finds_an_album_and_its_tracks_in_musicbrainz() {
        const ID: &str = "0123456789ab-cdef-0123-4567-89abcdef";
        let release = |id: &str, group: &str, status: &str, also: Value| {
            json!({ "id": id, "title": "Dusk", "status": status, "date": "2001", "track-count": 2,
                "artist-credit": [{ "name": "A", "joinphrase": " & " }, { "name": "B" }],
                "release-group": { "id": group, "secondary-types": also } })
        };
        let get = |path: &str, query: Query| match path {
            "/release" => {
                assert_eq!(query[0].1, "release:(dusk or dawn 2) AND artist:(a b)");
                Ok(json!({ "releases": [
                    release("1", "g1", "Bootleg", json!([])), release("2", "g2", "Official", json!(["Live"])),
                    release("3", "g3", "Official", json!([])), release("4", "g3", "Official", json!([])),
                    json!({ "id": "5", "title": "Dusk", "date": "1997", "track-count": 2, "release-group": { "id": "g3" } }),
                ] }))
            }
            _ if path == format!("/release/{ID}") => Ok(json!({ "title": "Dusk", "artist-credit": [{ "name": "A" }], "media": [
                { "position": 1, "tracks": [{ "position": 1, "title": "One", "length": 61_500, "artist-credit": [{ "name": "A" }] }] },
                { "position": 2, "tracks": [{ "position": 1, "title": "Two", "artist-credit": [{ "name": "C" }] }] },
            ] })),
            _ => Err(path.into()),
        };
        let found = answer(Kind::MusicBrainz, &ask(json!({ "database": "x", "query": "Dusk OR (Dawn): 2", "artist": "A/B" })), &get).unwrap();
        let ids: Vec<_> = list(&found["candidates"]).map(|one| one["id"].as_str().unwrap()).collect();
        assert_eq!((ids, &found["candidates"][0]["artist"]), (vec!["3", "2", "1"], &json!("A & B")));
        let of_1997 = ask(json!({ "database": "x", "query": "dusk or dawn 2", "artist": "a b", "year": 1997 }));
        assert_eq!(answer(Kind::MusicBrainz, &of_1997, &get).unwrap()["candidates"][0]["id"], "5");
        let found = answer(Kind::MusicBrainz, &ask(json!({ "database": "x", "id": ID })), &get).unwrap();
        assert_eq!(found["tracks"][0], json!({ "disc": 1, "track": 1, "title": "One", "seconds": 61 }));
        assert_eq!(found["tracks"][1]["artist"], "C");
        assert!(answer(Kind::MusicBrainz, &ask(json!({ "database": "x", "query": "?!" })), &get).is_err());
        assert!(answer(Kind::MusicBrainz, &ask(json!({ "database": "x", "query": "a", "kind": "film" })), &get).is_err());
        assert!(answer(Kind::Tmdb, &ask(json!({ "database": "x", "query": "a", "kind": "album" })), &get).is_err());
    }

    #[test]
    fn finds_the_albums_a_track_is_on() {
        let get = |_: &str, _: Query| {
            Ok(json!({ "recordings": [
                { "title": "One", "length": 5000, "artist-credit": [{ "name": "A" }], "releases": [
                    { "id": "1", "title": "Hits", "status": "Official", "release-group": { "secondary-types": ["Compilation"] } },
                    { "id": "2", "title": "Dusk", "status": "Official", "date": "2001-02",
                      "media": [{ "position": 1, "track": [{ "number": "7" }] }] },
                ] },
                { "title": "one", "artist-credit": [{ "name": "a" }] },
            ] }))
        };
        let found = answer(Kind::MusicBrainz, &ask(json!({ "database": "x", "query": "one", "kind": "track" })), &get).unwrap();
        assert_eq!(found["candidates"].as_array().unwrap().len(), 1);
        let album = &found["candidates"][0]["albums"][0];
        assert_eq!((&album["title"], &album["track"], &album["year"]), (&json!("Dusk"), &json!(7), &json!(2001)));
    }

    #[test]
    fn an_id_is_no_way_into_the_address() {
        let get = |path: &str, _: Query| panic!("asked for {path}");
        for kind in [Kind::Tvmaze, Kind::Tmdb, Kind::Omdb, Kind::MusicBrainz] {
            for id in ["../x", "tv/1?x", "tv/../1", "tt1/..", "person/1", "-1"] {
                assert!(answer(kind, &ask(json!({ "database": "x", "id": id })), &get).is_err(), "{id}");
            }
        }
        assert!(answer(Kind::Tmdb, &ask(json!({ "database": "x" })), &get).is_err());
    }

    #[test]
    fn a_missing_season_leaves_the_candidates() {
        let get = |path: &str, _: Query| match path {
            "/search/tv" => Ok(json!({ "results": [{ "id": 1, "name": "Dusk" }, { "id": 2, "name": "Dusk" }] })),
            "/movie/7" => Ok(json!({ "id": 7, "title": "Dusk" })),
            _ => Err("nothing there".into()),
        };
        let found = answer(Kind::Tmdb, &ask(json!({ "database": "x", "query": "dusk", "season": 5 })), &get).unwrap();
        assert_eq!(found["candidates"].as_array().unwrap().len(), 2);
        assert_eq!(found["episodes"]["error"], "nothing there");
        assert_eq!(answer(Kind::Tmdb, &ask(json!({ "database": "x", "id": "movie/7", "season": 1 })), &get), Err("movie/7 is a film".into()));
    }

    #[test]
    fn musicbrainz_is_asked_again_when_it_is_busy() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let serve = std::thread::spawn(move || {
            for status in ["503 Busy", "200 OK"] {
                let (mut socket, _) = server.accept().unwrap();
                let head: Vec<_> = BufReader::new(&socket).lines().map_while(Result::ok).take_while(|line| !line.is_empty()).collect();
                assert!(head.iter().any(|line| line.to_lowercase().starts_with("user-agent: mediadesk/")));
                write!(socket, "HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").unwrap();
            }
        });
        let database = Database { name: "x".into(), kind: Kind::MusicBrainz, url };
        assert_eq!(get(&database, None, "/release", &[]), Ok(json!({})));
        serve.join().unwrap();
    }

    #[test]
    fn a_key_goes_only_where_it_cannot_be_read() {
        for url in ["https://api.example.org", "http://localhost:8080/x", "http://127.0.0.1"] {
            assert!(is_safe(url), "{url}");
        }
        for url in ["http://example.org", "http://localhost.example.org", "http://localhost:1@example.org", "ftp://x", ""] {
            assert!(!is_safe(url), "{url}");
        }
    }
}
