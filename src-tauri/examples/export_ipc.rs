//! Writes the IPC bindings and the recorded wire samples into a directory.
//! Run it through `pnpm generate:ipc` or `pnpm check:ipc`, not directly.

use std::error::Error;
use std::path::Path;

use orbit_os_lib::ipc::types::PlanetsSnapshot;
use orbit_os_lib::providers::{
    ActionId, Badge, IconRef, PlanetId, PlanetSpec, ProviderId, Urgency,
};
use orbit_os_lib::store::orbit_apps::OrbitAppsInfo;
use orbit_os_lib::store::pins::PlanetPin;

fn planet(external_id: &str, icon: IconRef) -> PlanetSpec {
    PlanetSpec {
        id: PlanetId::from(format!("apps:{external_id}")),
        provider_id: ProviderId::from("apps"),
        orbit: "tools".to_owned(),
        title: external_id.to_owned(),
        subtitle: None,
        icon,
        weight: 0.0,
        urgency: Urgency::None,
        badge: None,
        primary_action: ActionId::from("open"),
        starts_at: None,
        ends_at: None,
    }
}

fn pin(external_id: &str, orbit: &str, slot: Option<u8>, hidden: bool) -> PlanetPin {
    PlanetPin {
        planet_id: PlanetId::from(format!("apps:{external_id}")),
        orbit: orbit.to_owned(),
        slot,
        hidden,
    }
}

/// Covers every enum variant, every optional field in both states, and each kind of pin.
fn sample() -> PlanetsSnapshot {
    PlanetsSnapshot {
        planets: vec![
            planet("plain", IconRef::Glyph("circle".to_owned())),
            PlanetSpec {
                subtitle: Some("Editor".to_owned()),
                weight: 0.75,
                urgency: Urgency::Soon,
                badge: Some(Badge::Count(3)),
                starts_at: Some(1_700_000_000_000.0),
                ends_at: Some(1_700_003_600_000.0),
                ..planet("pinned", IconRef::App("code".to_owned()))
            },
            PlanetSpec {
                weight: 1.0,
                urgency: Urgency::Now,
                badge: Some(Badge::Text("new".to_owned())),
                ..planet("hidden", IconRef::Image("cover".to_owned()))
            },
            planet("moved", IconRef::Glyph("circle".to_owned())),
        ],
        pins: vec![
            pin("hidden", "tools", None, true),
            pin("moved", "projects", Some(4), false),
            pin("pinned", "tools", Some(10), false),
        ],
        orbit_apps: OrbitAppsInfo {
            favorites: vec![PlanetId::from("apps:pinned")],
            frequent: vec![PlanetId::from("apps:plain")],
            newly_added: vec![PlanetId::from("apps:plain")],
        },
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let directory = std::env::args()
        .nth(1)
        .ok_or("usage: export_ipc <directory>")?;
    let directory = Path::new(&directory);
    orbit_os_lib::ipc::export_bindings(&directory.join("generated.ts"))?;
    let json = serde_json::to_string_pretty(&sample())?;
    std::fs::write(directory.join("planets-snapshot.json"), json + "\n")?;
    Ok(())
}
