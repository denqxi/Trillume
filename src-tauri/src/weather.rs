//! The weather in a city the user picked, from Open-Meteo. Only the typed city name and
//! then its coordinates are sent, and nothing before a city is picked.
use crate::search::escape;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::c_void;
use windows::{
    Win32::Networking::WinHttp::*,
    core::{Error, HSTRING, Result, w},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    pub name: String,
    /// Tells cities with the same name apart, such as "England, United Kingdom".
    pub region: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub celsius: f64,
    pub sky: Sky,
    pub night: bool,
}

/// Whole degrees, as shown.
pub fn degrees(celsius: f64, fahrenheit: bool) -> i32 {
    (if fahrenheit { celsius * 1.8 + 32.0 } else { celsius }).round() as i32
}

/// From the WMO's weather codes.
fn sky(code: i64) -> Sky {
    match code {
        0 => Sky::Clear,
        1 | 2 => Sky::Partly,
        45 | 48 => Sky::Fog,
        51..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95..=99 => Sky::Storm,
        _ => Sky::Cloudy,
    }
}

fn parse_reading(text: &str) -> Option<Reading> {
    let answer: Value = serde_json::from_str(text).ok()?;
    let now = &answer["current"];
    Some(Reading {
        celsius: now["temperature_2m"].as_f64()?,
        sky: sky(now["weather_code"].as_i64()?),
        night: now["is_day"].as_i64()? == 0,
    })
}

fn parse_cities(text: &str) -> Option<Vec<City>> {
    let answer: Value = serde_json::from_str(text).ok()?;
    let Some(found) = answer["results"].as_array() else { return Some(vec![]) };
    let city = |one: &Value| {
        let text = |key: &str| one[key].as_str().filter(|text| !text.is_empty());
        let region: Vec<&str> = ["admin1", "country"].into_iter().filter_map(text).collect();
        Some(City {
            name: text("name")?.into(),
            region: region.join(", "),
            latitude: one["latitude"].as_f64()?,
            longitude: one["longitude"].as_f64()?,
        })
    };
    Some(found.iter().filter_map(city).collect())
}

fn cities_link(query: &str) -> (&'static str, String) {
    ("geocoding-api.open-meteo.com", format!("/v1/search?name={}&count=6&language=en", escape(query)))
}

fn reading_link(city: &City) -> (&'static str, String) {
    let (latitude, longitude) = (city.latitude, city.longitude);
    let wanted = "temperature_2m,weather_code,is_day";
    let path = format!("/v1/forecast?latitude={latitude:.2}&longitude={longitude:.2}&current={wanted}");
    ("api.open-meteo.com", path)
}

/// Cities with this name. `None` when the service cannot be reached.
pub fn find(query: &str) -> Option<Vec<City>> {
    parse_cities(&fetch(cities_link(query))?)
}

pub fn read(city: &City) -> Option<Reading> {
    parse_reading(&fetch(reading_link(city))?)
}

/// Closes its web handle when done.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() { Err(Error::from_thread()) } else { Ok(Self(raw)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn fetch((host, path): (&str, String)) -> Option<String> {
    get(host, &path).inspect_err(|e| eprintln!("no answer from {host}: {e}")).ok()?
}

/// WinHTTP rather than the newer HttpClient, which refuses the valid certificate of
/// api.open-meteo.com.
fn get(host: &str, path: &str) -> Result<Option<String>> {
    const MOST_BYTES: usize = 1 << 20;
    const TIMEOUT_MS: i32 = 10_000;
    unsafe {
        let session = Handle::new(WinHttpOpen(None, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)?;
        let server = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, what, None, Some((&raw mut status).cast()), &mut size, std::ptr::null_mut())?;
        if status != 200 {
            return Ok(None);
        }
        let mut body = vec![];
        let mut part = [0u8; 8192];
        while body.len() < MOST_BYTES {
            let mut read = 0;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read)?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&part[..read as usize]);
        }
        Ok(String::from_utf8(body).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn city() -> City {
        City { name: "London".into(), region: "England, United Kingdom".into(), latitude: 51.50853, longitude: -0.12574 }
    }

    #[test]
    fn the_answer_becomes_a_reading() {
        let text = r#"{"current":{"time":"2026-12-31T13:45","temperature_2m":6.9,"weather_code":61,"is_day":0}}"#;
        assert_eq!(parse_reading(text), Some(Reading { celsius: 6.9, sky: Sky::Rain, night: true }));
        assert_eq!(parse_reading(r#"{"error":true,"reason":"busy"}"#), None);
        assert_eq!(parse_reading("<html>"), None);
    }

    #[test]
    fn weather_codes_become_skies() {
        let seen = [0, 1, 2, 3, 45, 48, 51, 67, 80, 82, 71, 77, 85, 86, 95, 99].map(sky);
        use Sky::*;
        assert_eq!(
            seen,
            [Clear, Partly, Partly, Cloudy, Fog, Fog, Rain, Rain, Rain, Rain, Snow, Snow, Snow, Snow, Storm, Storm]
        );
    }

    #[test]
    fn degrees_are_whole_in_either_unit() {
        assert_eq!(degrees(28.6, false), 29);
        assert_eq!(degrees(-0.4, false), 0);
        assert_eq!(degrees(-40.0, true), -40);
        assert_eq!(degrees(20.0, true), 68);
    }

    #[test]
    fn found_cities_say_where_they_are() {
        let text = r#"{"results":[
            {"name":"London","latitude":51.50853,"longitude":-0.12574,"country":"United Kingdom","admin1":"England"},
            {"name":"Singapore","latitude":1.28967,"longitude":103.85007,"country":"Singapore"},
            {"name":"No place"}]}"#;
        let found = parse_cities(text).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], city());
        assert_eq!(found[1].region, "Singapore");
        assert_eq!(parse_cities(r#"{"generationtime_ms":0.5}"#), Some(vec![]), "nothing found");
        assert_eq!(parse_cities("<html>"), None);
    }

    #[test]
    fn links_carry_only_the_city() {
        assert!(cities_link("são paulo&x=1").1.contains("name=s%C3%A3o%20paulo%26x%3D1&"));
        let (host, link) = reading_link(&city());
        assert_eq!(host, "api.open-meteo.com");
        // Two decimals are about a kilometer, plenty for weather.
        assert!(link.contains("latitude=51.51&longitude=-0.13&"), "{link}");
    }

    #[test]
    #[ignore = "asks Open-Meteo about London"]
    fn london_has_weather() {
        let found = find("London").unwrap();
        println!("{:?}", found[0]);
        println!("{:?}", read(&found[0]).unwrap());
    }
}
