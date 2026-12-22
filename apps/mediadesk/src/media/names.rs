//! Names for files by the templates: films and episodes get what their present
//! names say, sound files what their tags do.

use super::audio::AudioInfo;
use media_core::rename::{check, stem};
use media_core::settings::NameTemplates;
use std::ops::Range;

/// Words release names add after the title.
const RELEASE: &[&str] = &[
    "2160p", "1440p", "1080p", "1080i", "720p", "576p", "480p", "360p", "4k", "uhd", "fhd", "webdl", "webrip", "web-dl",
    "web-rip", "bluray", "blu-ray", "bdrip", "brrip", "bdremux", "bdrmx", "remux", "dvdrip", "dvdscr", "hdrip", "hdtv",
    "hdtvrip", "satrip", "tvrip", "x264", "x265", "h264", "h265", "hevc", "xvid", "divx", "aac", "ac3", "eac3", "dts",
    "hdr10", "10bit", "lostfilm", "amzn", "dsnp", "rarbg",
];
/// Such words too, but only before another of them: a title may have them.
const WEAK: &[&str] = &["web", "proper", "repack", "hdr", "rus", "ukr", "eng"];

/// What the user says about all the files, over what their names say.
#[derive(Default)]
pub struct Given {
    pub title: Option<String>,
    pub year: Option<String>,
}

/// What a name says about its file.
#[derive(Debug, Default, PartialEq)]
struct Facts {
    title: String,
    year: Option<String>,
    /// `S01E02`; a film has none.
    episode: Option<String>,
    episode_title: Option<String>,
}

/// The name the template gives the file, or why there is none. `folder` is the
/// way to it, `/`-separated: an episode may have its series only there.
pub fn new_name(name: &str, folder: &str, templates: &NameTemplates, given: &Given) -> Result<String, String> {
    let mut facts = read(stem(name));
    fill_from_folders(&mut facts, folder);
    if let Some(title) = &given.title {
        facts.title = title.clone();
    }
    if given.year.is_some() {
        facts.year = given.year.clone();
    }
    let template = if facts.episode.is_some() { &templates.episode } else { &templates.film };
    Ok(format!("{}{}", fill(template, &facts)?, extension(name)))
}

/// What an episode's name, or the folders it is in, say of its series.
#[derive(Debug, PartialEq)]
pub struct Series {
    pub title: String,
    pub year: Option<String>,
    /// Two digits at least: `01`.
    pub season: String,
}

/// The series of an episode, or `None` for a file that isn't one. `folder` is
/// the way to it, `/`-separated.
pub fn series(name: &str, folder: &str) -> Option<Series> {
    let mut facts = read(stem(name));
    fill_from_folders(&mut facts, folder);
    let season = season(&facts)?.to_string();
    Some(Series { title: facts.title, year: facts.year, season }).filter(|series| !series.title.is_empty())
}

/// The folders a template gives an episode of the series, from `{n}`, `{y}`
/// and `{s}`. Without a year, the brackets around it go too.
pub fn series_folders(template: &str, series: &Series) -> Result<Vec<String>, String> {
    let facts = Facts {
        title: series.title.clone(),
        year: Some(series.year.clone().unwrap_or_default()),
        episode: Some(format!("S{}E01", series.season)),
        episode_title: None,
    };
    media_core::placing::way(&fill(template, &facts)?)
}

/// The series a folder is named for, with its year if it says it: `Show` and
/// 2010 for `Show (2010)`. A folder that names a season, like `Season 1` or
/// the release `Show.S01.1080p`, is no series' folder.
pub fn series_of_folder(dir: &str) -> Option<(String, Option<String>)> {
    if before_season(dir) != dir {
        return None;
    }
    let Facts { title, year, .. } = read(dir);
    Some((title, year)).filter(|(title, _)| !title.is_empty())
}

/// The season a folder is for, when it says no more than that: 1 for
/// `Season 01`, `S1` or `1 сезон`.
pub fn season_of_folder(dir: &str) -> Option<u32> {
    if !before_season(dir).is_empty() {
        return None;
    }
    dir.split(|c: char| !c.is_ascii_digit()).find(|digits| !digits.is_empty())?.parse().ok()
}

/// The season of an episode, as in `S01E02`.
fn season(facts: &Facts) -> Option<&str> {
    facts.episode.as_deref()?.get(1..)?.split('E').next()
}

/// The name the template gives a sound file with these tags, or why there is none.
pub fn track_name(name: &str, template: &str, tags: &AudioInfo) -> Result<String, String> {
    Ok(format!("{}{}", fill_track(template, tags)?, extension(name)))
}

/// The end of the name from the last dot on.
fn extension(name: &str) -> &str {
    &name[stem(name).len()..]
}

/// Whether the file's name says it is an episode.
pub fn is_episode(name: &str) -> bool {
    read(stem(name)).episode.is_some()
}

/// The name the template gives a made-up film or episode, or why it can't be
/// used: it has to have a title, and nothing unknown.
pub fn sample(template: &str, episode: bool) -> Result<String, String> {
    let word = |text: &str| Some(text.to_string());
    let (facts, extension) = if episode {
        let (title, year) = ("Caminandes".into(), word("2016"));
        (Facts { title, year, episode: word("S01E03"), episode_title: word("Llamigos") }, "mp4")
    } else {
        (Facts { title: "Sintel".into(), year: word("2010"), ..Facts::default() }, "mkv")
    };
    if !template.contains("{n}") {
        return Err("{n}, the title, is missing".into());
    }
    if episode && !template.contains("{s00e00}") {
        return Err("{s00e00}, the episode's number, is missing".into());
    }
    checked(format!("{}.{extension}", fill(template, &facts)?))
}

/// The name the template gives a made-up sound file, or why it can't be used.
pub fn track_sample(template: &str) -> Result<String, String> {
    if !template.contains("{title}") {
        return Err("{title} is missing".into());
    }
    let word = |text: &str| Some(text.to_string());
    let tags = AudioInfo {
        title: word("Northbound"),
        artist: word("Pavlo Ost"),
        album: word("Harbour"),
        track: Some(3),
        ..AudioInfo::default()
    };
    checked(format!("{}.mp3", fill_track(template, &tags)?))
}

/// The name, if Windows takes it.
fn checked(name: String) -> Result<String, String> {
    check(&name).map(|_| name)
}

/// Puts the tags into the template. Characters Windows has no place for in a
/// name become `_`.
fn fill_track(template: &str, tags: &AudioInfo) -> Result<String, String> {
    let mut name = String::new();
    let mut rest = template;
    while let Some((before, (key, after))) = rest.split_once('{').and_then(|(b, r)| Some((b, r.split_once('}')?))) {
        name.push_str(before);
        rest = after;
        let value = match key {
            "title" => tags.title.clone(),
            "artist" => tags.artist.clone(),
            "album" => tags.album.clone(),
            "track" => tags.track.map(|track| format!("{track:02}")),
            _ => return Err(format!("{{{key}}} is not known here")),
        };
        let value = value.map(|value| value.trim().to_string()).filter(|value| !value.is_empty());
        let value = value.ok_or_else(|| format!("no {key} in its tags"))?;
        name.extend(value.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }));
    }
    name.push_str(rest);
    Ok(name)
}

/// Puts the facts into the template. An episode's name may be missing: it then
/// goes with the brackets around it and what sets it off from the rest.
fn fill(template: &str, facts: &Facts) -> Result<String, String> {
    let mut name = String::new();
    let mut rest = template;
    while let Some((before, (key, after))) = rest.split_once('{').and_then(|(b, r)| Some((b, r.split_once('}')?))) {
        name.push_str(before);
        rest = after;
        let value = match key {
            "n" => Some(facts.title.as_str()).filter(|title| !title.is_empty()).ok_or("no title in the name")?,
            "y" => facts.year.as_deref().ok_or("no year in the name")?,
            "s00e00" => facts.episode.as_deref().ok_or("no episode number in the name")?,
            "s" => season(facts).ok_or("no season in the name")?,
            "t" => facts.episode_title.as_deref().unwrap_or_default(),
            _ => return Err(format!("{{{key}}} is not known here")),
        };
        if value.is_empty() {
            let open = name.chars().last().filter(|c| "([".contains(*c));
            if let Some(inside) = open.and_then(|c| rest.strip_prefix(if c == '(' { ')' } else { ']' })) {
                name.pop();
                rest = inside;
            }
            name.truncate(name.trim_end_matches(is_separator).len());
        }
        name.push_str(value);
    }
    name.push_str(rest);
    Ok(name)
}

/// Reads a file's name without its extension.
fn read(name: &str) -> Facts {
    let words = words(name);
    let release = (0..words.len()).find(|&i| is_release(name, &words[i..])).unwrap_or(words.len());
    let Some((episode, marker)) = episode(name, &words) else {
        let year = year(name, &words[..release]).or_else(|| year(name, &words));
        let end = year.iter().chain(words.get(release)).map(|word| word.start).min().unwrap_or(name.len());
        return Facts { title: clean(&name[..end]), year: year.map(|word| name[word].into()), ..Facts::default() };
    };
    let before = &words[..marker.start];
    // Only the year right before the number is the series'; another is in its title.
    let year = year(name, before).filter(|year| before.last() == Some(year));
    let start = words[marker.start].start;
    let title = clean(&name[..year.as_ref().map_or(start, |year| year.start)]);
    let episode_title = episode_title(name, &words, marker.end);
    Facts {
        title,
        year: year.map(|word| name[word].into()),
        episode: Some(episode),
        episode_title: Some(episode_title).filter(|title| !title.is_empty()),
    }
}

/// The episode's name: what is in brackets right after its number, or all until
/// the release's words. `after` is the first word past the number.
fn episode_title(name: &str, words: &[Range<usize>], after: usize) -> String {
    let rest = &name[words[after - 1].end..];
    if is_release(name, &words[after..]) {
        return String::new();
    }
    if let Some(inside) = rest.trim_start_matches(is_separator).strip_prefix('[') {
        return clean(inside.split_once(']').map_or(inside, |(inside, _)| inside));
    }
    // `S01E05-GRP`: whose release it is.
    if words.len() == after + 1 && rest.strip_prefix('-').is_some_and(|group| group.len() > 1 && !group.contains(char::is_lowercase) && !group.starts_with(' ')) {
        return String::new();
    }
    let until = (after..words.len()).find(|&i| is_release(name, &words[i..])).map_or(name.len(), |i| words[i].start);
    clean(&name[words[after - 1].end..until])
}

/// Takes what the name lacks from the folders it is in, the nearest first.
fn fill_from_folders(facts: &mut Facts, folder: &str) {
    for dir in folder.split('/').rev().filter(|dir| !dir.is_empty()) {
        let found = read(if facts.episode.is_some() { before_season(dir) } else { dir });
        // Only a season, or a folder of one episode.
        if facts.episode.is_some() && (found.title.is_empty() || found.episode.is_some()) {
            continue;
        }
        if facts.title.is_empty() && facts.episode.is_some() {
            facts.title = found.title.clone();
        }
        // Only a folder of the same name tells the year.
        if facts.year.is_none() && found.title.to_lowercase() == facts.title.to_lowercase() {
            facts.year = found.year;
        }
        return;
    }
}

/// Where the words of a name are: letters and digits between anything else.
fn words(name: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut open = false;
    for (at, c) in name.char_indices() {
        let end = at + c.len_utf8();
        match words.last_mut() {
            Some(word) if open && c.is_alphanumeric() => word.end = end,
            _ if c.is_alphanumeric() => words.push(at..end),
            _ => {}
        }
        open = c.is_alphanumeric();
    }
    words
}

/// Whether a release's words begin with the first of these.
fn is_release(name: &str, words: &[Range<usize>]) -> bool {
    let Some(word) = words.first() else { return false };
    let rest = name[word.start..].to_lowercase();
    // `WEB-DL` is two words.
    let known = RELEASE.iter().any(|known| {
        rest.strip_prefix(known).is_some_and(|after| !after.starts_with(char::is_alphanumeric))
    });
    known || (WEAK.contains(&name[word.clone()].to_lowercase().as_str()) && is_release(name, &words[1..]))
}

/// The word that is the year: the last one in brackets, else the last one that
/// doesn't begin the name.
fn year(name: &str, words: &[Range<usize>]) -> Option<Range<usize>> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // A film may be announced for the next year.
    let last = 1970 + now / 31_556_952 + 1;
    let is_year = |word: &&Range<usize>| word.len() == 4 && name[(*word).clone()].parse().is_ok_and(|y: u64| (1900..=last).contains(&y));
    let in_brackets = |word: &&Range<usize>| name[..word.start].ends_with('(') && name[word.end..].starts_with(')');
    let years = || words.iter().filter(is_year);
    years().rfind(in_brackets).or_else(|| years().rfind(|word| word.start > 0)).cloned()
}

/// The number of an episode as `S01E02`, and the words that say it. Known are
/// `S01E02`, `S01.E02`, `1x02`, and several at once: `S01E02-E03`.
fn episode(name: &str, words: &[Range<usize>]) -> Option<(String, Range<usize>)> {
    let word = |i: usize| words.get(i).map(|word| without_version(name[word.clone()].to_lowercase())).unwrap_or_default();
    for i in 0..words.len() {
        let first = word(i);
        let (season, mut episodes, mut end) = if let Some((season, episode)) = first.split_once('x') {
            (season.to_string(), vec![episode.to_string()], i + 1)
        } else if let Some(rest) = first.strip_prefix('s') {
            match rest.split_once('e') {
                Some((season, episodes)) => (season.to_string(), episodes.split('e').map(String::from).collect(), i + 1),
                None => (rest.to_string(), word(i + 1).strip_prefix('e').map(String::from).into_iter().collect(), i + 2),
            }
        } else {
            continue;
        };
        let is_number = |text: &String, most: usize| (1..=most).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        if episodes.is_empty() || !is_number(&season, 2) || !episodes.iter().all(|e| is_number(e, 3)) {
            continue;
        }
        loop {
            let next = word(end);
            // `E01-02`, as against `E01 - 02`.
            let joined = words.get(end).is_some_and(|word| &name[words[end - 1].end..word.start] == "-") && next.len() > 1;
            let Some(number) = next.strip_prefix('e').or(joined.then_some(&*next)).filter(|e| is_number(&e.to_string(), 3)) else { break };
            episodes.push(number.to_string());
            end += 1;
        }
        let episodes: Vec<String> = episodes.iter().map(|e| format!("E{e:0>2}")).collect();
        return Some((format!("S{season:0>2}{}", episodes.join("-")), i..end));
    }
    None
}

/// `s01e05v2` is the fifth episode, released again.
fn without_version(word: String) -> String {
    let cut = word.rsplit_once('v').filter(|(before, after)| before.ends_with(|c: char| c.is_ascii_digit()) && after.len() == 1);
    cut.map(|(before, _)| before.to_string()).unwrap_or(word)
}

/// A folder's name up to where it says the season: `Show` for `Show.S01.1080p`,
/// nothing for `Season 1`.
fn before_season(dir: &str) -> &str {
    let words = words(dir);
    let word = |i: usize| words.get(i).map(|word| dir[word.clone()].to_lowercase()).unwrap_or_default();
    let is_number = |text: &str| (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    let is_season = |i: &usize| {
        let (this, next) = (word(*i), word(i + 1));
        let says_season = |text: &str| ["season", "сезон"].contains(&text);
        this.strip_prefix('s').is_some_and(is_number)
            || (says_season(&this) && is_number(&next))
            || (is_number(&this) && says_season(&next))
            || (words.len() == 1 && this == "specials")
    };
    (0..words.len()).find(is_season).map_or(dir, |i| &dir[..words[i].start])
}

/// A title as it is written: without a release group before it and separators
/// around it, with spaces for the dots between its words.
fn clean(text: &str) -> String {
    let after_group = text.trim_start().strip_prefix('[').and_then(|rest| rest.split_once(']')).map(|(_, rest)| rest);
    let text = after_group.filter(|rest| rest.contains(char::is_alphanumeric)).unwrap_or(text).replace('_', " ");
    let text = text.trim_start_matches(|c| is_separator(c) || ")]".contains(c));
    let text = text.trim_end_matches(|c| is_separator(c) || "([".contains(c));
    // With spaces between the words a dot is part of them: `Mr. Robot`.
    let text = if text.contains(' ') { text.to_string() } else { text.replace('.', " ") };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_separator(c: char) -> bool {
    " ._-–—".contains(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, folder: &str) -> Result<String, String> {
        new_name(name, folder, &NameTemplates::default(), &Given::default())
    }

    #[test]
    fn names_films() {
        for (name, new) in [
            ("Sintel.2010.1080p.BluRay.x264-GRP.mkv", "Sintel.(2010).mkv"),
            ("Bad Times at the El Royale (2018).avi", "Bad Times at the El Royale.(2018).avi"),
            ("Blade.Runner.2049.2017.2160p.mkv", "Blade Runner 2049.(2017).mkv"),
            ("2001.A.Space.Odyssey.1968.mkv", "2001 A Space Odyssey.(1968).mkv"),
            ("1917.(2019).mkv", "1917.(2019).mkv"),
            ("Mr. Nobody (2009) [1080p].mkv", "Mr. Nobody.(2009).mkv"),
            ("[Group] Some_Film_(1999).mkv", "Some Film.(1999).mkv"),
            ("Charlotte's.Web.2006.WEB-DL.mkv", "Charlotte's Web.(2006).mkv"),
            ("Spider-Man.2002.mkv", "Spider-Man.(2002).mkv"),
            ("A.Proper.Violence.2011.mkv", "A Proper Violence.(2011).mkv"),
            ("Film.1080p.2015.mkv", "Film.(2015).mkv"),
            ("Тіні забутих предків (1965).mkv", "Тіні забутих предків.(1965).mkv"),
        ] {
            assert_eq!(named(name, "").as_deref(), Ok(new));
        }
        assert_eq!(named("Sintel.mkv", "Films/Sintel (2010)").as_deref(), Ok("Sintel.(2010).mkv"));
        for name in ["Sintel.mkv", "2012.mkv", "Film.1080p.mkv"] {
            assert_eq!(named(name, "Films (2010)"), Err("no year in the name".into()));
        }
    }

    #[test]
    fn names_episodes() {
        for (name, new) in [
            ("condor.s01e02.1080p.web-dl.mkv", "condor.S01E02.mkv"),
            ("Condor.S01E01.[What Loneliness].avi", "Condor.S01E01.[What Loneliness].avi"),
            ("Condor - 1x01 - What Loneliness.avi", "Condor.S01E01.[What Loneliness].avi"),
            ("Condor.2018.S02E03.A.Former.KGB.Man.720p.mkv", "Condor.S02E03.[A Former KGB Man].mkv"),
            ("Mr. Robot S01.E10.mkv", "Mr. Robot.S01E10.mkv"),
            ("Show.S01E01-E02.Pilot.mkv", "Show.S01E01-E02.[Pilot].mkv"),
            ("Show.S01E01E02.mkv", "Show.S01E01-E02.mkv"),
            ("Show.s1e5.rus.LostFilm.TV.avi", "Show.S01E05.avi"),
            ("Anime.S01E100.mkv", "Anime.S01E100.mkv"),
            ("Show.S01E01-02.mkv", "Show.S01E01-E02.mkv"),
            ("Show.S01E02.WEB.x264-GRP.mkv", "Show.S01E02.mkv"),
            ("Show.S01E05-GRP.mkv", "Show.S01E05.mkv"),
            ("Condor.S01E03.[A Proper Plan].mkv", "Condor.S01E03.[A Proper Plan].mkv"),
            ("Show (2019) S01E05v2.mkv", "Show.S01E05.mkv"),
            ("Show.S01E01.PROPER.720p.mkv", "Show.S01E01.mkv"),
        ] {
            assert_eq!(named(name, "").as_deref(), Ok(new));
        }
        for folder in ["Show.S01.1080p.WEB-DL", "Show (2019)/S01", "Show/Сезон 1", "Show/1 сезон", "Show - Season 1"] {
            assert_eq!(named("S01E02.mkv", folder).as_deref(), Ok("Show.S01E02.mkv"), "{folder}");
        }
        assert_eq!(named("S01E02.mkv", "TV/Condor.(2018)/Season 1").as_deref(), Ok("Condor.S01E02.mkv"));
        assert_eq!(named("S01E02.mkv", ""), Err("no title in the name".into()));
    }

    #[test]
    fn its_own_names_stay() {
        for (name, folder) in [
            ("sintel.2010.mkv", ""), ("E.T. the Extra-Terrestrial (1982).mkv", ""), ("Mr. Robot S01E01 Pilot.mkv", ""),
            ("1x02 - The End.mkv", "Show (2001)/Season 1"),
        ] {
            let new = named(name, folder).unwrap();
            assert_eq!(named(&new, folder), Ok(new.clone()));
        }
    }

    #[test]
    fn what_the_user_gives_wins() {
        let templates = NameTemplates { film: "{n} ({y})".into(), episode: "{n} ({y}) - {s00e00} - {t}".into(), ..NameTemplates::default() };
        let given = Given { title: Some("Кондор".into()), year: Some("2018".into()) };
        let name = |name| new_name(name, "", &templates, &given).unwrap();
        assert_eq!(name("x.mkv"), "Кондор (2018).mkv");
        assert_eq!(name("x.s01e01.mkv"), "Кондор (2018) - S01E01.mkv");
    }

    #[test]
    fn shows_templates_on_a_made_up_file() {
        let usual = NameTemplates::default();
        assert_eq!(sample(&usual.film, false).as_deref(), Ok("Sintel.(2010).mkv"));
        assert_eq!(sample(&usual.episode, true).as_deref(), Ok("Caminandes.S01E03.[Llamigos].mp4"));
        assert!(is_episode("S01E02.mkv") && !is_episode("Sintel.2010.mkv"));
        for (template, episode) in [("{y}", false), ("{n}.{x}", false), ("{n}.{s00e00}", false), ("{n}.{t}", true), ("{n}/{s00e00}", true)] {
            assert!(sample(template, episode).is_err(), "{template}");
        }
    }

    #[test]
    fn names_tracks_by_their_tags() {
        let word = |text: &str| Some(text.to_string());
        let tags = AudioInfo { title: word("What? / Why"), artist: word(" Some Band "), track: Some(3), ..AudioInfo::default() };
        assert_eq!(track_name("x.y.MP3", "{artist} - {title}", &tags).as_deref(), Ok("Some Band - What_ _ Why.MP3"));
        assert_eq!(track_name("x.mp3", "{track} {title}", &tags).as_deref(), Ok("03 What_ _ Why.mp3"));
        assert_eq!(track_name("x.mp3", "{album} - {title}", &tags), Err("no album in its tags".into()));
        assert_eq!(track_sample(&NameTemplates::default().audio).as_deref(), Ok("Pavlo Ost - Northbound.mp3"));
        for template in ["{artist}", "{title} {n}", "{artist}/{title}", "%artist% - %title%"] {
            assert!(track_sample(template).is_err(), "{template}");
        }
    }

    #[test]
    fn tells_the_series_and_its_folders() {
        let template = "{n} ({y})/Season {s}";
        let found = series("Pioneer One 2x01 Home.mkv", "Old seasons").unwrap();
        assert_eq!((found.title.as_str(), found.year.as_deref(), found.season.as_str()), ("Pioneer One", None, "02"));
        assert_eq!(series_folders(template, &found).unwrap(), ["Pioneer One", "Season 02"]);
        let found = series("S01E03.mkv", "TV/Condor.(2018)/Season 1").unwrap();
        assert_eq!(series_folders(template, &found).unwrap(), ["Condor (2018)", "Season 01"]);
        assert_eq!(series("Sintel (2010).mkv", "Films"), None);
        assert_eq!(series_of_folder("Pioneer One (2010)"), Some(("Pioneer One".into(), Some("2010".into()))));
        assert_eq!([series_of_folder("Season 2"), series_of_folder("Show.S01.1080p")], [None, None]);
        let seasons = ["Season 01", "S2", "3 сезон", "Specials", "Show S01"].map(season_of_folder);
        assert_eq!(seasons, [Some(1), Some(2), Some(3), None, None]);
    }

    #[test]
    fn reads_odd_names_without_failing() {
        for name in ["", ".", "[", "[]", "s", "sxe", "x", "S01E", "İ.2010", "ẞ S01E01 [", "(((2010", "💾 1x01"] {
            let _ = named(&format!("{name}.mkv"), name);
        }
    }
}
