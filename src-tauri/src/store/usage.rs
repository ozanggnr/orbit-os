//! How often and when a planet was activated. Drives planet weight in M8.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

use super::pins::PRUNE_AFTER_MS;
use super::StoreError;
use crate::providers::{PlanetId, ProviderId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    /// Unix milliseconds.
    pub last_used: i64,
    pub count: i64,
}

/// Counts one activation. `last_used` never goes backwards if the system clock does.
pub fn record(
    connection: &Connection,
    planet_id: &PlanetId,
    now_ms: i64,
) -> Result<(), StoreError> {
    connection.execute(
        "INSERT INTO usage (planet_id, last_used, count, last_seen) VALUES (?1, ?2, 1, ?2)
         ON CONFLICT (planet_id) DO UPDATE SET
             last_used = max(last_used, excluded.last_used),
             count = count + 1,
             last_seen = max(last_seen, excluded.last_seen)",
        params![planet_id.as_str(), now_ms],
    )?;
    Ok(())
}

/// Marks present planets as seen at `now_ms` and deletes usage rows for this provider that have
/// been absent for more than 30 days.
pub fn touch_and_prune(
    connection: &Connection,
    provider_id: &ProviderId,
    present: &[PlanetId],
    now_ms: i64,
) -> Result<usize, StoreError> {
    let prefix = format!("{}:*", provider_id.as_str());
    connection.execute(
        "UPDATE usage SET last_seen = ?1 WHERE planet_id GLOB ?2 AND last_seen = 0",
        params![now_ms, prefix],
    )?;
    let mut touch = connection
        .prepare("UPDATE usage SET last_seen = max(last_seen, ?1) WHERE planet_id = ?2")?;
    for id in present {
        touch.execute(params![now_ms, id.as_str()])?;
    }
    let cutoff = now_ms.saturating_sub(PRUNE_AFTER_MS);
    let deleted = connection.execute(
        "DELETE FROM usage WHERE planet_id GLOB ?1 AND last_seen > 0 AND last_seen < ?2",
        params![prefix, cutoff],
    )?;
    Ok(deleted)
}

pub fn get(connection: &Connection, planet_id: &PlanetId) -> Result<Option<Usage>, StoreError> {
    let usage = connection
        .query_row(
            "SELECT last_used, count FROM usage WHERE planet_id = ?1",
            [planet_id.as_str()],
            |row| {
                Ok(Usage {
                    last_used: row.get(0)?,
                    count: row.get(1)?,
                })
            },
        )
        .optional()?;
    Ok(usage)
}

/// Days until an activation counts half as much.
const HALF_LIFE_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;
/// Decayed activation count that closes half of the distance to the full weight.
const HALF_SCORE: f64 = 5.0;

/// The weight of a planet after its usage: more and more recent activations move it towards 1.
pub fn weight(base: f64, usage: Usage, now_ms: i64) -> f64 {
    let age = now_ms.saturating_sub(usage.last_used).max(0) as f64;
    let score = usage.count.max(0) as f64 * 0.5_f64.powf(age / HALF_LIFE_MS);
    (base + (1.0 - base) * score / (score + HALF_SCORE)).clamp(0.0, 1.0)
}

pub fn all(connection: &Connection) -> Result<HashMap<PlanetId, Usage>, StoreError> {
    let mut statement = connection.prepare("SELECT planet_id, last_used, count FROM usage")?;
    let rows = statement.query_map([], |row| {
        let id: String = row.get(0)?;
        let usage = Usage {
            last_used: row.get(1)?,
            count: row.get(2)?,
        };
        Ok((PlanetId::from(id), usage))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::super::Db;
    use super::*;

    #[test]
    fn weight_grows_with_use_and_fades_with_time() {
        let used = |count| Usage {
            last_used: 0,
            count,
        };
        let week = HALF_LIFE_MS as i64;
        assert_eq!(weight(0.4, used(0), 0), 0.4);
        assert!((weight(0.4, used(5), 0) - 0.7).abs() < 1e-9);
        assert!(weight(0.4, used(50), 0) > weight(0.4, used(5), 0));
        assert!(weight(0.4, used(10), week) < weight(0.4, used(10), 0));
        assert!((weight(0.4, used(10), week) - 0.7).abs() < 1e-9);
        assert!(weight(1.0, used(1_000_000), 0) <= 1.0);
        // A clock that went backwards does not add weight.
        assert_eq!(weight(0.4, used(5), -week), weight(0.4, used(5), 0));
    }

    #[test]
    fn counts_activations_and_keeps_the_latest_time() {
        let db = Db::open_in_memory().unwrap();
        let id = PlanetId::from("apps:code");
        assert_eq!(db.transaction(|c| get(c, &id)).unwrap(), None);
        for now in [100, 300, 200] {
            db.transaction(|c| record(c, &id, now)).unwrap();
        }
        assert_eq!(
            db.transaction(|c| get(c, &id)).unwrap(),
            Some(Usage {
                last_used: 300,
                count: 3
            })
        );
    }

    #[test]
    fn absent_usage_rows_are_pruned_after_30_days() {
        let db = Db::open_in_memory().unwrap();
        let day = 24 * 60 * 60 * 1000;
        let t0 = 100 * day;
        let keep = PlanetId::from("apps:keep");
        let gone = PlanetId::from("apps:gone");
        db.transaction(|c| {
            record(c, &keep, t0)?;
            record(c, &gone, t0)
        })
        .unwrap();

        let provider = ProviderId::from("apps");
        let deleted = db
            .transaction(|c| {
                touch_and_prune(c, &provider, std::slice::from_ref(&keep), t0 + 31 * day)
            })
            .unwrap();
        assert_eq!(deleted, 1);
        assert!(db.transaction(|c| get(c, &keep)).unwrap().is_some());
        assert!(db.transaction(|c| get(c, &gone)).unwrap().is_none());
    }
}
