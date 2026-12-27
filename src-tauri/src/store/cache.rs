//! Last good planets per provider, shown as stale data while a provider fails.

use rusqlite::{params, Connection};

use super::StoreError;
use crate::providers::{PlanetSpec, ProviderId};

/// Replaces every cached planet of one provider. Call it inside a transaction.
pub fn replace(
    connection: &Connection,
    provider_id: &ProviderId,
    planets: &[PlanetSpec],
    fetched_at_ms: i64,
) -> Result<(), StoreError> {
    connection.execute(
        "DELETE FROM provider_cache WHERE provider_id = ?1",
        [provider_id.as_str()],
    )?;
    let mut insert = connection.prepare(
        "INSERT INTO provider_cache (provider_id, planet_id, spec_json, fetched_at)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for planet in planets {
        insert.execute(params![
            provider_id.as_str(),
            planet.id.as_str(),
            serde_json::to_string(planet)?,
            fetched_at_ms
        ])?;
    }
    Ok(())
}

/// Cached planets, ordered by id. A row written by an incompatible version is an error.
pub fn load(
    connection: &Connection,
    provider_id: &ProviderId,
) -> Result<Vec<PlanetSpec>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT spec_json FROM provider_cache WHERE provider_id = ?1 ORDER BY planet_id",
    )?;
    let rows: Vec<String> = statement
        .query_map([provider_id.as_str()], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    rows.iter()
        .map(|json| Ok(serde_json::from_str(json)?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{provider_state, Db};
    use super::*;
    use crate::providers::fake::planet;

    fn db_with(provider_id: &ProviderId) -> Db {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| {
            provider_state::ensure(c, provider_id)?;
            replace(c, provider_id, &[planet("a", "1"), planet("a", "2")], 1)
        })
        .unwrap();
        db
    }

    #[test]
    fn replace_swaps_one_provider_and_leaves_others() {
        let (a, b) = (ProviderId::from("a"), ProviderId::from("b"));
        let db = db_with(&a);
        db.transaction(|c| {
            provider_state::ensure(c, &b)?;
            replace(c, &b, &[planet("b", "1")], 1)?;
            replace(c, &a, &[planet("a", "3")], 2)
        })
        .unwrap();
        assert_eq!(db.transaction(|c| load(c, &a)).unwrap(), [planet("a", "3")]);
        assert_eq!(db.transaction(|c| load(c, &b)).unwrap(), [planet("b", "1")]);
    }

    #[test]
    fn a_failed_replace_keeps_the_old_rows() {
        let a = ProviderId::from("a");
        let db = db_with(&a);
        let duplicate = [planet("a", "9"), planet("a", "9")];
        assert!(db.transaction(|c| replace(c, &a, &duplicate, 2)).is_err());
        assert_eq!(db.transaction(|c| load(c, &a)).unwrap().len(), 2);
    }

    #[test]
    fn deleting_a_provider_removes_its_cache() {
        let a = ProviderId::from("a");
        let db = db_with(&a);
        db.transaction(|c| {
            c.execute("DELETE FROM provider_state WHERE provider_id = 'a'", [])?;
            Ok(())
        })
        .unwrap();
        assert!(db.transaction(|c| load(c, &a)).unwrap().is_empty());
    }
}
