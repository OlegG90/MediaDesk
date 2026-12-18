//! Searches in the film and series databases from the settings. MediaHub makes
//! the requests itself: neither Pi nor the model sees a key.

use media_core::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

use crate::settings::AppSettings;

const TIMEOUT: Duration = Duration::from_secs(15);
const MOST_BYTES: u64 = 5 * 1024 * 1024;
const CANDIDATES: usize = 5;
const CAST: usize = 10;
/// The service the keys are kept under in Windows Credential Manager.
const KEYS: &str = "MediaHub lookup";

/// Which way a database is asked.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Tvmaze,
    Tmdb,
    Omdb,
}

impl Kind {
    fn needs_key(self) -> bool {
        self != Kind::Tvmaze
    }

    fn usual_url(self) -> &'static str {
        match self {
            Kind::Tvmaze => "https://api.tvmaze.com",
            Kind::Tmdb => "https://api.themoviedb.org/3",
            Kind::Omdb => "https://www.omdbapi.com",
        }
    }
}

/// A database in the settings. Its name is how the model and the key refer to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Source {
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) url: String,
}

/// The databases until the user changes the list.
pub(crate) fn usual_sources() -> Vec<Source> {
    let source = |name: &str, kind: Kind| Source { name: name.into(), kind, url: kind.usual_url().into() };
    vec![source("TVmaze", Kind::Tvmaze), source("TMDb", Kind::Tmdb), source("OMDb", Kind::Omdb)]
}

/// A database as the settings page shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceInfo {
    #[serde(flatten)]
    source: Source,
    needs_key: bool,
    has_key: bool,
}

impl SourceInfo {
    fn is_ready(&self) -> bool {
        self.has_key || !self.needs_key
    }
}

pub(crate) fn sources(store: &Store<AppSettings>) -> Vec<SourceInfo> {
    let info = |source: Source| SourceInfo {
        needs_key: source.kind.needs_key(),
        has_key: source.kind.needs_key() && key(&source.name).is_some(),
        source,
    };
    store.read(AppSettings::sources).into_iter().map(info).collect()
}

/// The names of the databases that can be asked.
pub(crate) fn ready(store: &Store<AppSettings>) -> Vec<String> {
    sources(store).into_iter().filter(SourceInfo::is_ready).map(|info| info.source.name).collect()
}

/// Adds a database; an empty `url` means the usual one.
pub(crate) fn add(store: &Store<AppSettings>, name: &str, kind: Kind, url: &str) -> Result<(), String> {
    let (name, url) = (name.trim(), url.trim().trim_end_matches('/'));
    let url = if url.is_empty() { kind.usual_url() } else { url };
    if name.is_empty() {
        return Err("the database needs a name".into());
    }
    if !is_safe(url) {
        return Err("the address has to start with https://".into());
    }
    let mut sources = store.read(AppSettings::sources);
    if sources.iter().any(|source| source.name.eq_ignore_ascii_case(name)) {
        return Err(format!("there is a database {name} already"));
    }
    sources.push(Source { name: name.into(), kind, url: url.into() });
    store.update(|s| s.lookups = Some(sources));
    store.save()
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
pub(crate) fn remove(store: &Store<AppSettings>, name: &str) -> Result<(), String> {
    set_key(name, "")?;
    let mut sources = store.read(AppSettings::sources);
    sources.retain(|source| source.name != name);
    store.update(|s| s.lookups = Some(sources));
    store.save()
}

fn key(name: &str) -> Option<String> {
    keyring::Entry::new(KEYS, name).ok()?.get_password().ok()
}

/// Keeps the key of a database in Windows Credential Manager; an empty one is removed.
pub(crate) fn set_key(name: &str, key: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYS, name).map_err(|e| e.to_string())?;
    let result = match key.trim() {
        "" => entry.delete_credential(),
        key => entry.set_password(key),
    };
    match result {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("the key can't be kept: {e}")),
    }
}

/// What the model asks for.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Ask {
    source: String,
    #[serde(default)]
    query: Option<String>,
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
}

/// Answers the model's question, or says why not. Blocks while it waits for the network.
pub(crate) fn run(store: &Store<AppSettings>, ask: &Ask) -> Result<Value, String> {
    let sources = store.read(AppSettings::sources);
    let Some(source) = sources.iter().find(|source| source.name.eq_ignore_ascii_case(ask.source.trim())) else {
        return Err(format!("there is no database {}; there are: {}", ask.source, ready(store).join(", ")));
    };
    let key = key(&source.name);
    if key.is_none() && source.kind.needs_key() {
        return Err(format!("{} has no key in MediaHub's settings; there are: {}", source.name, ready(store).join(", ")));
    }
    answer(source.kind, ask, &|path, query| get(source, key.as_deref(), path, query))
}

type Query<'a> = &'a [(&'a str, String)];
/// Reads a path of the database as JSON.
type Get<'a> = &'a dyn Fn(&str, Query) -> Result<Value, String>;

fn answer(kind: Kind, ask: &Ask, get: Get) -> Result<Value, String> {
    let id = ask.id.as_deref().map(str::trim).filter(|id| !id.is_empty());
    let query = ask.query.as_deref().map(str::trim).filter(|query| !query.is_empty());
    match (id, query) {
        (Some(id), _) => {
            let mut found = match kind {
                Kind::Tvmaze => tvmaze::details(number(id)?, get),
                Kind::Tmdb => tmdb::details(id, ask, get),
                Kind::Omdb => omdb::details(id, get),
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
            None if ask.season.is_some() => "tv",
            None => "multi",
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
            None if ask.season.is_some() => params.push(("type", "series".into())),
            None => {}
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
        for (ours, theirs) in [("plot", "Plot"), ("genres", "Genre"), ("cast", "Actors")] {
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

/// Reads JSON from the database. What went wrong is told without the address:
/// the key may be in it.
fn get(source: &Source, key: Option<&str>, path: &str, query: Query) -> Result<Value, String> {
    let name = &source.name;
    let config = ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false);
    let agent: ureq::Agent = config.build().into();
    let mut request = agent.get(format!("{}{path}", source.url)).header("Accept", "application/json");
    for (parameter, value) in query {
        request = request.query(parameter, value);
    }
    request = match (source.kind, key) {
        // TMDb has long tokens, and short keys of the older kind.
        (Kind::Tmdb, Some(key)) if key.len() > 40 => request.header("Authorization", format!("Bearer {key}")),
        (Kind::Tmdb, Some(key)) => request.query("api_key", key),
        (Kind::Omdb, Some(key)) => request.query("apikey", key),
        _ => request,
    };
    let mut response = request.call().map_err(|e| match e {
        ureq::Error::Timeout(_) => format!("{name} did not answer in time"),
        _ => format!("{name} can't be reached"),
    })?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(format!("{name} refused the key")),
        404 => return Err(format!("{name} has nothing there")),
        429 => return Err(format!("{name} gets too many requests; try again later")),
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
        let found = answer(Kind::Tvmaze, &ask(json!({ "source": "x", "query": "condor", "year": 2018, "season": 1 })), &get).unwrap();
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
        let found = answer(Kind::Tmdb, &ask(json!({ "source": "x", "query": "dusk" })), &get).unwrap();
        assert_eq!(found["candidates"].as_array().unwrap().len(), 1);
        assert_eq!((&found["candidates"][0]["id"], &found["candidates"][0]["year"]), (&json!("movie/7"), &json!(2019)));
        let found = answer(Kind::Tmdb, &ask(json!({ "source": "x", "id": "movie/7" })), &get).unwrap();
        assert_eq!((&found["cast"], &found["year"]), (&json!(["A"]), &Value::Null));
    }

    #[test]
    fn nothing_found_in_omdb_is_no_error_but_a_bad_key_is() {
        let says = |error: &'static str| move |_: &str, _: Query| Ok(json!({ "Response": "False", "Error": error }));
        let ask = ask(json!({ "source": "x", "query": "dusk" }));
        assert_eq!(answer(Kind::Omdb, &ask, &says("Movie not found!")).unwrap()["candidates"], json!([]));
        assert!(answer(Kind::Omdb, &ask, &says("Invalid API key!")).is_err());
    }

    #[test]
    fn an_id_is_no_way_into_the_address() {
        let get = |path: &str, _: Query| panic!("asked for {path}");
        for kind in [Kind::Tvmaze, Kind::Tmdb, Kind::Omdb] {
            for id in ["../x", "tv/1?x", "tv/../1", "tt1/..", "person/1", "-1"] {
                assert!(answer(kind, &ask(json!({ "source": "x", "id": id })), &get).is_err(), "{id}");
            }
        }
        assert!(answer(Kind::Tmdb, &ask(json!({ "source": "x" })), &get).is_err());
    }

    #[test]
    fn a_missing_season_leaves_the_candidates() {
        let get = |path: &str, _: Query| match path {
            "/search/tv" => Ok(json!({ "results": [{ "id": 1, "name": "Dusk" }, { "id": 2, "name": "Dusk" }] })),
            "/movie/7" => Ok(json!({ "id": 7, "title": "Dusk" })),
            _ => Err("nothing there".into()),
        };
        let found = answer(Kind::Tmdb, &ask(json!({ "source": "x", "query": "dusk", "season": 5 })), &get).unwrap();
        assert_eq!(found["candidates"].as_array().unwrap().len(), 2);
        assert_eq!(found["episodes"]["error"], "nothing there");
        assert_eq!(answer(Kind::Tmdb, &ask(json!({ "source": "x", "id": "movie/7", "season": 1 })), &get), Err("movie/7 is a film".into()));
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
