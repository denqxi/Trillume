//! How this PC is online.
use serde::Serialize;
use windows::Networking::Connectivity::{ConnectionProfile, NetworkConnectivityLevel as Level, NetworkInformation};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Wifi,
    Wired,
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Network {
    pub kind: Kind,
    /// Arcs above the dot of the Wi-Fi icon, 0 to 3.
    pub arcs: u8,
    pub internet: bool,
    pub name: String,
}

struct Seen {
    wifi: bool,
    bars: Option<u8>,
    internet: bool,
    name: String,
}

pub fn read() -> Network {
    describe(profile().map(|profile| Seen {
        wifi: profile.IsWlanConnectionProfile().unwrap_or(false),
        bars: profile.GetSignalBars().and_then(|bars| bars.Value()).ok(),
        internet: level(&profile) == Level::InternetAccess,
        name: profile.ProfileName().unwrap_or_default().to_string(),
    }))
}

/// The connection that reaches the internet, or else any that is up.
fn profile() -> Option<ConnectionProfile> {
    NetworkInformation::GetInternetConnectionProfile().ok().or_else(|| {
        let all = NetworkInformation::GetConnectionProfiles().ok()?;
        all.into_iter().find(|profile| level(profile) != Level::None)
    })
}

fn level(profile: &ConnectionProfile) -> Level {
    profile.GetNetworkConnectivityLevel().unwrap_or(Level::None)
}

fn describe(seen: Option<Seen>) -> Network {
    let Some(Seen { wifi, bars, internet, name }) = seen else {
        return Network { kind: Kind::None, arcs: 0, internet: false, name: String::new() };
    };
    // Windows counts up to 5 bars; the first is the dot.
    let arcs = bars.map_or(3, |bars| bars.saturating_sub(1).min(3));
    Network { kind: if wifi { Kind::Wifi } else { Kind::Wired }, arcs, internet, name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signal_becomes_arcs() {
        let wifi = |bars| Some(Seen { wifi: true, bars, internet: true, name: "Home".into() });
        let arcs = |bars| describe(wifi(Some(bars))).arcs;
        assert_eq!([arcs(0), arcs(1), arcs(2), arcs(3), arcs(4), arcs(5)], [0, 0, 1, 2, 3, 3]);
        assert_eq!(describe(wifi(None)).arcs, 3, "an unknown signal is not a weak one");
        assert_eq!(describe(wifi(Some(5))).kind, Kind::Wifi);
    }

    #[test]
    fn a_cable_and_no_network_are_told_apart() {
        let cable = describe(Some(Seen { wifi: false, bars: None, internet: false, name: "Office".into() }));
        assert_eq!((cable.kind, cable.internet, cable.name.as_str()), (Kind::Wired, false, "Office"));
        assert_eq!(describe(None).kind, Kind::None);
    }

    #[test]
    #[ignore = "reads this PC"]
    fn prints_the_status_and_how_long_it_takes() {
        crate::pins::init_com();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let network = read();
            let network_took = start.elapsed();
            println!("{:?} arcs {} internet {} | {network_took:?}", network.kind, network.arcs, network.internet);
            let start = std::time::Instant::now();
            println!("{:?} | {:?}", crate::volume::read(), start.elapsed());
        }
    }
}
