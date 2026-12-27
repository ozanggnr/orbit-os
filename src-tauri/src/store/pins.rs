//! User placement of planets: pinned slot and hidden flag.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::StoreError;
use crate::providers::planet::is_slug;
use crate::providers::{PlanetId, ProviderId};

/// Slots per orbit. Mirrors `SLOT_COUNT` in `src/engine/slots.ts`. It is exported to the generated
/// bindings, where a contract test compares the two. The `planet_pins.slot` CHECK uses it as well.
pub const PIN_SLOT_COUNT: u8 = 72;
/// Rows for planets absent from a provider's full refresh for longer than this are deleted.
pub const PRUNE_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanetPin {
    pub planet_id: PlanetId,
    /// Orbit the slot belongs to. The slot is ignored once the planet sits on another orbit.
    pub orbit: String,
    /// `None` means the planet is only hidden, not pinned.
    pub slot: Option<u8>,
    pub hidden: bool,
}

fn from_row(row: &Row<'_>) -> rusqlite::Result<PlanetPin> {
    Ok(PlanetPin {
        planet_id: PlanetId::from(row.get::<_, String>(0)?),
        orbit: row.get(1)?,
        slot: row.get(2)?,
        hidden: row.get(3)?,
    })
}

pub fn list(connection: &Connection) -> Result<Vec<PlanetPin>, StoreError> {
    let mut statement = connection
        .prepare("SELECT planet_id, orbit, slot, hidden FROM planet_pins ORDER BY planet_id")?;
    let pins = statement
        .query_map([], from_row)?
        .collect::<Result<_, _>>()?;
    Ok(pins)
}

pub fn get(connection: &Connection, planet_id: &PlanetId) -> Result<Option<PlanetPin>, StoreError> {
    let pin = connection
        .query_row(
            "SELECT planet_id, orbit, slot, hidden FROM planet_pins WHERE planet_id = ?1",
            [planet_id.as_str()],
            from_row,
        )
        .optional()?;
    Ok(pin)
}

pub fn upsert(connection: &Connection, pin: &PlanetPin) -> Result<(), StoreError> {
    upsert_at(connection, pin, 0)
}

pub fn upsert_at(connection: &Connection, pin: &PlanetPin, now_ms: i64) -> Result<(), StoreError> {
    if pin.slot.is_some_and(|slot| slot >= PIN_SLOT_COUNT) {
        return Err(StoreError::Invalid("the slot is out of range"));
    }
    if pin.slot.is_none() && !pin.hidden {
        return Err(StoreError::Invalid("the pin has no effect; remove it"));
    }
    if !is_slug(&pin.orbit) || !pin.planet_id.is_well_formed() {
        return Err(StoreError::Invalid("the planet or orbit id is not valid"));
    }
    connection.execute(
        "INSERT INTO planet_pins (planet_id, orbit, slot, hidden, last_seen) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (planet_id) DO UPDATE SET
             orbit = excluded.orbit,
             slot = excluded.slot,
             hidden = excluded.hidden,
             last_seen = max(last_seen, excluded.last_seen)",
        params![
            pin.planet_id.as_str(),
            pin.orbit,
            pin.slot,
            pin.hidden,
            now_ms.max(0)
        ],
    )?;
    Ok(())
}

/// Marks present planets as seen at `now_ms` and deletes rows for this provider that have been
/// absent for more than 30 days.
pub fn touch_and_prune(
    connection: &Connection,
    provider_id: &ProviderId,
    present: &[PlanetId],
    now_ms: i64,
) -> Result<usize, StoreError> {
    let prefix = format!("{}:*", provider_id.as_str());
    // Migrated rows with last_seen = 0 get a 30-day grace window starting from this refresh.
    connection.execute(
        "UPDATE planet_pins SET last_seen = ?1 WHERE planet_id GLOB ?2 AND last_seen = 0",
        params![now_ms, prefix],
    )?;
    let mut touch = connection
        .prepare("UPDATE planet_pins SET last_seen = max(last_seen, ?1) WHERE planet_id = ?2")?;
    for id in present {
        touch.execute(params![now_ms, id.as_str()])?;
    }
    let cutoff = now_ms.saturating_sub(PRUNE_AFTER_MS);
    let deleted = connection.execute(
        "DELETE FROM planet_pins WHERE planet_id GLOB ?1 AND last_seen > 0 AND last_seen < ?2",
        params![prefix, cutoff],
    )?;
    Ok(deleted)
}

/// Returns whether a pin existed.
pub fn remove(connection: &Connection, planet_id: &PlanetId) -> Result<bool, StoreError> {
    let removed = connection.execute(
        "DELETE FROM planet_pins WHERE planet_id = ?1",
        [planet_id.as_str()],
    )?;
    Ok(removed > 0)
}

/// Removes every pin, so all planets return to their automatic place.
pub fn clear(connection: &Connection) -> Result<(), StoreError> {
    connection.execute("DELETE FROM planet_pins", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Db;
    use super::*;

    fn pin(slot: Option<u8>, hidden: bool) -> PlanetPin {
        PlanetPin {
            planet_id: PlanetId::from("apps:code"),
            orbit: "tools".to_owned(),
            slot,
            hidden,
        }
    }

    #[test]
    fn upsert_list_and_remove() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| upsert(c, &pin(Some(10), false)))
            .unwrap();
        db.transaction(|c| upsert(c, &pin(None, true))).unwrap();
        assert_eq!(db.transaction(list).unwrap(), [pin(None, true)]);

        let id = PlanetId::from("apps:code");
        assert!(db.transaction(|c| remove(c, &id)).unwrap());
        assert!(!db.transaction(|c| remove(c, &id)).unwrap());
        assert!(db.transaction(list).unwrap().is_empty());
    }

    #[test]
    fn meaningless_or_malformed_pins_are_refused() {
        let db = Db::open_in_memory().unwrap();
        let broken = [
            pin(None, false),
            PlanetPin {
                orbit: "Tools X".to_owned(),
                ..pin(Some(1), false)
            },
            PlanetPin {
                planet_id: PlanetId::from("code"),
                ..pin(Some(1), false)
            },
        ];
        for pin in broken {
            let result = db.transaction(|c| upsert(c, &pin));
            assert!(matches!(result, Err(StoreError::Invalid(_))), "{pin:?}");
        }
    }

    #[test]
    fn slot_limit_matches_the_table_check() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| upsert(c, &pin(Some(PIN_SLOT_COUNT - 1), false)))
            .unwrap();
        assert!(matches!(
            db.transaction(|c| upsert(c, &pin(Some(PIN_SLOT_COUNT), false))),
            Err(StoreError::Invalid(_))
        ));
        let raw = db.transaction(|c| {
            c.execute("UPDATE planet_pins SET slot = ?1", [PIN_SLOT_COUNT])?;
            Ok(())
        });
        assert!(raw.is_err());
    }

    #[test]
    fn absent_pins_are_pruned_after_30_days_only_for_that_provider() {
        let db = Db::open_in_memory().unwrap();
        let day = 24 * 60 * 60 * 1000;
        let t0 = 100 * day;
        let apps_keep = PlanetPin {
            planet_id: PlanetId::from("apps:keep"),
            orbit: "tools".to_owned(),
            slot: Some(1),
            hidden: false,
        };
        let apps_gone = PlanetPin {
            planet_id: PlanetId::from("apps:gone"),
            orbit: "tools".to_owned(),
            slot: Some(2),
            hidden: false,
        };
        let git_other = PlanetPin {
            planet_id: PlanetId::from("git:repo"),
            orbit: "projects".to_owned(),
            slot: Some(3),
            hidden: false,
        };
        db.transaction(|c| {
            upsert_at(c, &apps_keep, t0)?;
            upsert_at(c, &apps_gone, t0)?;
            upsert_at(c, &git_other, t0)
        })
        .unwrap();

        let provider = ProviderId::from("apps");
        // At 29 days, nothing is pruned.
        let deleted = db
            .transaction(|c| {
                touch_and_prune(
                    c,
                    &provider,
                    std::slice::from_ref(&apps_keep.planet_id),
                    t0 + 29 * day,
                )
            })
            .unwrap();
        assert_eq!(deleted, 0);

        // At 31 days, only `apps:gone` is pruned; `apps:keep` and `git:repo` survive.
        let deleted = db
            .transaction(|c| {
                touch_and_prune(
                    c,
                    &provider,
                    std::slice::from_ref(&apps_keep.planet_id),
                    t0 + 31 * day,
                )
            })
            .unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(db.transaction(list).unwrap(), [apps_keep, git_other]);
    }
}
