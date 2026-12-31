//! Search from the center pill: installed apps, then hand-offs to files and the web.

use crate::{pins::take_string, weather::City};
use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_Link_TargetParsingPath,
        UI::Shell::{
            BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
            KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
        },
    },
    core::Interface,
};

const MOST_APPS: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Its name inside Windows' apps folder.
    pub id: String,
    /// The program behind it. Empty for Store apps.
    pub exe: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    App,
    Files,
    Web,
    City,
    NoWeather,
    /// Only says something.
    Note,
}

/// One line of the results panel.
#[derive(Clone, Serialize)]
pub struct Row {
    pub kind: Kind,
    pub key: String,
    pub name: String,
    pub query: String,
}

/// Everything in the Start menu's app list.
pub fn installed() -> Vec<Entry> {
    crate::pins::init_com();
    let mut found = vec![];
    unsafe {
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
        else {
            return found;
        };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else {
            return found;
        };
        loop {
            let mut next = [None];
            if items.Next(&mut next, None).is_err() {
                break;
            }
            let [Some(item)] = next else { break };
            let text = |form| item.GetDisplayName(form).ok().and_then(take_string);
            if let (Some(name), Some(id)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING)) {
                let exe = item
                    .cast::<IShellItem2>()
                    .and_then(|item| item.GetString(&PKEY_Link_TargetParsingPath))
                    .ok()
                    .and_then(take_string)
                    .unwrap_or_default();
                found.push(Entry { name, id, exe });
            }
        }
    }
    found
}

/// The best matches: names that start with the query, then words that do, then the rest.
pub fn rank<'a>(query: &str, apps: &'a [Entry]) -> Vec<&'a Entry> {
    let query = query.to_lowercase();
    let wanted: Vec<&str> = query.split_whitespace().collect();
    let query = wanted.join(" ");
    if query.is_empty() {
        return vec![];
    }
    let score = |name: &str| {
        let words: Vec<&str> = name.split_whitespace().collect();
        let initials: String = words.iter().filter_map(|word| word.chars().next()).collect();
        if name.starts_with(&query) {
            Some(0)
        } else if name.contains(&format!(" {query}")) {
            Some(1)
        } else if wanted.iter().all(|part| words.iter().any(|word| word.starts_with(part))) {
            Some(2)
        } else if name.contains(&query) {
            Some(3)
        } else if query.chars().count() > 1 && initials.starts_with(&query) {
            Some(4)
        } else {
            None
        }
    };
    let mut hits: Vec<_> = apps
        .iter()
        .filter_map(|app| {
            let name = app.name.to_lowercase();
            Some((score(&name)?, name, app))
        })
        .collect();
    hits.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    hits.into_iter().map(|(_, _, app)| app).take(MOST_APPS).collect()
}

/// The city picker's lines. `found` is `None` when the weather service cannot be reached.
/// Each city's key is its place in `found`.
pub fn city_rows(found: Option<&[City]>) -> Vec<Row> {
    let row = |kind, key: String, name: &str| Row { kind, key, name: name.into(), query: String::new() };
    match found {
        None => vec![row(Kind::Note, String::new(), "Can\u{2019}t reach the weather service")],
        Some([]) => vec![row(Kind::Note, String::new(), "No city with that name")],
        Some(cities) => cities
            .iter()
            .enumerate()
            .map(|(i, city)| {
                let name = if city.region.is_empty() { city.name.clone() } else { format!("{}, {}", city.name, city.region) };
                row(Kind::City, i.to_string(), &name)
            })
            .collect(),
    }
}

pub fn no_weather_row() -> Row {
    Row { kind: Kind::NoWeather, key: String::new(), name: "Turn off the weather".into(), query: String::new() }
}

pub fn rows(query: &str, apps: &[Entry]) -> Vec<Row> {
    let query = query.trim();
    if query.is_empty() {
        return vec![];
    }
    let row = |kind, key: &str, name: String| Row { kind, key: key.into(), name, query: query.into() };
    let mut rows: Vec<Row> =
        rank(query, apps).into_iter().map(|app| row(Kind::App, &app.id, app.name.clone())).collect();
    rows.push(row(Kind::Files, "", format!("Search files for \u{201c}{query}\u{201d}")));
    rows.push(row(Kind::Web, "", format!("Search the web for \u{201c}{query}\u{201d}")));
    rows
}

/// Everything but plain letters and digits is escaped, so a query cannot add options.
pub fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn web_link(query: &str) -> String {
    format!("https://www.google.com/search?q={}", escape(query))
}

pub fn files_link(query: &str) -> String {
    format!("search-ms:query={}", escape(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_city_picker_says_when_there_is_nothing() {
        let city = |name: &str, region: &str| City { name: name.into(), region: region.into(), latitude: 0.0, longitude: 0.0 };
        let rows = city_rows(Some(&[city("London", "England"), city("Nowhere", "")]));
        assert_eq!((rows[0].kind, rows[0].key.as_str(), rows[0].name.as_str()), (Kind::City, "0", "London, England"));
        assert_eq!(rows[1].name, "Nowhere");
        assert_eq!(city_rows(Some(&[]))[0].kind, Kind::Note);
        assert_ne!(city_rows(None)[0].name, city_rows(Some(&[]))[0].name);
    }

    fn find(query: &str, names: &[&str]) -> Vec<String> {
        let apps: Vec<Entry> =
            names.iter().map(|n| Entry { name: n.to_string(), id: format!("id:{n}"), exe: String::new() }).collect();
        rank(query, &apps).into_iter().map(|e| e.name.clone()).collect()
    }

    #[test]
    fn names_starting_with_the_query_come_first() {
        let names = ["Display Photos", "Adobe Photoshop", "Photos", "Telephoto", "Notepad"];
        assert_eq!(find("pho", &names), ["Photos", "Adobe Photoshop", "Display Photos", "Telephoto"]);
    }

    #[test]
    fn case_spacing_and_initials_are_forgiven() {
        assert_eq!(find("  VISUAL  st ", &["Visual Studio Code", "Visual Notes"]), ["Visual Studio Code"]);
        assert_eq!(find("vsc", &["Visual Studio Code", "Notepad"]), ["Visual Studio Code"]);
        assert!(find("", &["Notepad"]).is_empty());
        assert!(find("   ", &["Notepad"]).is_empty());
    }

    #[test]
    fn at_most_six_apps() {
        assert_eq!(find("a", &["A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8"]).len(), 6);
    }

    #[test]
    fn handoffs_carry_the_query_safely() {
        assert_eq!(web_link("c++ & é"), "https://www.google.com/search?q=c%2B%2B%20%26%20%C3%A9");
        assert_eq!(files_link("a&crumb=x"), "search-ms:query=a%26crumb%3Dx");
    }

    #[test]
    #[ignore = "reads this PC"]
    fn lists_installed_apps() {
        let apps = installed();
        println!("{} apps, e.g. {:?}", apps.len(), &apps[..5.min(apps.len())]);
        println!("{:?}", rank("chr", &apps));
        assert!(apps.iter().any(|a| a.name == "Google Chrome"));
    }
}
