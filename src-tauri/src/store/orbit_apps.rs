//! App-only orbit membership: user-picked Favorites and usage-driven auto-added Frequent apps
//! (ADR-0022). Ranking is pure and takes an injected clock so every threshold and decay edge has
//! deterministic unit tests.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::pins::PRUNE_AFTER_MS;
use super::usage::{self, Usage};
use super::StoreError;
use crate::providers::{PlanetId, PlanetSpec};

/// Launches within `AUTO_ADD_WINDOW_MS` required for an app to join the Frequent ring.
pub const MIN_LAUNCHES_TO_AUTO_ADD: usize = 3;
/// 14-day rolling window for joining the Frequent ring.
pub const AUTO_ADD_WINDOW_MS: i64 = 14 * 24 * 60 * 60 * 1000;
/// 30-day inactivity limit before an auto-added app leaves the Frequent ring.
pub const AUTO_REMOVE_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// Upper bound on a single batch of favorites saved from onboarding.
pub const MAX_FAVORITES_BATCH: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteRow {
    pub planet_id: PlanetId,
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoAddedRow {
    pub planet_id: PlanetId,
    pub added_at: i64,
    pub seen: bool,
}

/// Wire summary of which app planets belong on the orbit rings (`favorites` and `frequent`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OrbitAppsInfo {
    /// User-picked favorite app planet ids (always win toward `maxPlanets`).
    pub favorites: Vec<PlanetId>,
    /// Auto-added frequent app planet ids filling remaining slots up to `maxPlanets`.
    pub frequent: Vec<PlanetId>,
    /// Subset of `frequent` that have not yet been hovered once ("new" indicator).
    pub newly_added: Vec<PlanetId>,
}

/// Validates that `planet_id` is well-formed and belongs to the `apps` provider.
pub fn validate_app_id(planet_id: &PlanetId) -> Result<(), StoreError> {
    if !planet_id.is_well_formed() || !planet_id.as_str().starts_with("apps:") {
        return Err(StoreError::Invalid("only apps planets can be favorited"));
    }
    Ok(())
}

pub struct RankInput<'a> {
    pub planets: &'a [PlanetSpec],
    pub favorites: &'a [FavoriteRow],
    pub auto_added: &'a [AutoAddedRow],
    pub launch_counts_14d: &'a HashMap<PlanetId, usize>,
    pub usage: &'a HashMap<PlanetId, Usage>,
    pub hidden: &'a HashSet<PlanetId>,
    pub max_planets: u8,
    pub auto_add: bool,
    pub now_ms: i64,
}

/// Pure, deterministic orbit-app selection (ADR-0022).
/// - Only `provider_id == "apps"` planets qualify.
/// - Hidden apps are excluded from orbit membership.
/// - Favorites always win and count toward `max_planets`; when favorites fill or exceed the cap,
///   no auto-added apps appear.
/// - Auto-added apps qualify when they have `>= 3` launches in the last 14 days, or were already
///   auto-added and used within the last 30 days. Ranked by decayed usage weight.
fn sorted_favorite_ids(
    favorites: &[FavoriteRow],
    apps: &HashMap<&PlanetId, &PlanetSpec>,
) -> Vec<PlanetId> {
    let mut rows: Vec<&FavoriteRow> = favorites
        .iter()
        .filter(|row| apps.contains_key(&row.planet_id))
        .collect();
    rows.sort_by(|a, b| {
        a.added_at
            .cmp(&b.added_at)
            .then_with(|| a.planet_id.as_str().cmp(b.planet_id.as_str()))
    });
    rows.iter().map(|row| row.planet_id.clone()).collect()
}

pub fn select_orbit_apps(input: &RankInput<'_>) -> OrbitAppsInfo {
    let apps: HashMap<&PlanetId, &PlanetSpec> = input
        .planets
        .iter()
        .filter(|p| p.provider_id.as_str() == "apps" && !input.hidden.contains(&p.id))
        .map(|p| (&p.id, p))
        .collect();
    let favorites = sorted_favorite_ids(input.favorites, &apps);
    let fav_set: HashSet<&PlanetId> = favorites.iter().collect();
    let remaining = usize::from(input.max_planets).saturating_sub(favorites.len());
    if !input.auto_add || remaining == 0 {
        return OrbitAppsInfo {
            favorites,
            frequent: Vec::new(),
            newly_added: Vec::new(),
        };
    }

    let auto_map: HashMap<&PlanetId, &AutoAddedRow> = input
        .auto_added
        .iter()
        .map(|row| (&row.planet_id, row))
        .collect();
    let mut candidates = collect_auto_candidates(&apps, &fav_set, &auto_map, input);
    candidates.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.last_used.cmp(&a.last_used))
            .then_with(|| a.id.as_str().cmp(b.id.as_str()))
    });
    candidates.truncate(remaining);
    let frequent = candidates.iter().map(|c| c.id.clone()).collect();
    let newly_added = candidates
        .into_iter()
        .filter(|c| c.is_new)
        .map(|c| c.id)
        .collect();
    OrbitAppsInfo {
        favorites,
        frequent,
        newly_added,
    }
}

struct AutoCandidate {
    id: PlanetId,
    score: f64,
    last_used: i64,
    is_new: bool,
}

fn collect_auto_candidates(
    apps: &HashMap<&PlanetId, &PlanetSpec>,
    fav_set: &HashSet<&PlanetId>,
    auto_map: &HashMap<&PlanetId, &AutoAddedRow>,
    input: &RankInput<'_>,
) -> Vec<AutoCandidate> {
    let cutoff_30d = input.now_ms.saturating_sub(AUTO_REMOVE_AFTER_MS);
    let mut out = Vec::new();
    for (id, spec) in apps {
        if fav_set.contains(id) {
            continue;
        }
        let recent_count = input.launch_counts_14d.get(*id).copied().unwrap_or(0);
        let auto_row = auto_map.get(id).copied();
        let used = input.usage.get(*id).copied();
        let last_used = used.map_or(0, |u| u.last_used);
        let stays = auto_row.is_some() && used.is_some_and(|u| u.last_used >= cutoff_30d);
        let qualifies = recent_count >= MIN_LAUNCHES_TO_AUTO_ADD || stays;
        if !qualifies {
            continue;
        }
        let score = used.map_or(spec.weight, |u| usage::weight(spec.weight, u, input.now_ms));
        let is_new = auto_row.is_none_or(|row| !row.seen);
        out.push(AutoCandidate {
            id: (*id).clone(),
            score,
            last_used,
            is_new,
        });
    }
    out
}

pub fn add_favorite(
    connection: &Connection,
    planet_id: &PlanetId,
    now_ms: i64,
) -> Result<(), StoreError> {
    validate_app_id(planet_id)?;
    let ts = now_ms.max(0);
    connection.execute(
        "INSERT INTO app_favorites (planet_id, added_at, last_seen) VALUES (?1, ?2, ?2)
         ON CONFLICT (planet_id) DO UPDATE SET last_seen = max(last_seen, excluded.last_seen)",
        params![planet_id.as_str(), ts],
    )?;
    Ok(())
}

pub fn remove_favorite(connection: &Connection, planet_id: &PlanetId) -> Result<bool, StoreError> {
    validate_app_id(planet_id)?;
    let deleted = connection.execute(
        "DELETE FROM app_favorites WHERE planet_id = ?1",
        [planet_id.as_str()],
    )?;
    Ok(deleted > 0)
}

pub fn set_favorites(
    connection: &Connection,
    planet_ids: &[PlanetId],
    now_ms: i64,
) -> Result<(), StoreError> {
    if planet_ids.len() > MAX_FAVORITES_BATCH {
        return Err(StoreError::Invalid("too many favorite apps"));
    }
    for id in planet_ids {
        validate_app_id(id)?;
    }
    connection.execute("DELETE FROM app_favorites", [])?;
    let base = now_ms.max(0);
    let mut stmt = connection.prepare(
        "INSERT OR IGNORE INTO app_favorites (planet_id, added_at, last_seen) VALUES (?1, ?2, ?3)",
    )?;
    for (index, id) in planet_ids.iter().enumerate() {
        let ts = base.saturating_add(i64::try_from(index).unwrap_or(0));
        stmt.execute(params![id.as_str(), ts, base])?;
    }
    Ok(())
}

pub fn list_favorites(connection: &Connection) -> Result<Vec<FavoriteRow>, StoreError> {
    let mut stmt = connection
        .prepare("SELECT planet_id, added_at FROM app_favorites ORDER BY added_at, planet_id")?;
    let rows = stmt
        .query_map([], |row| {
            Ok(FavoriteRow {
                planet_id: PlanetId::from(row.get::<_, String>(0)?),
                added_at: row.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn list_auto_added(connection: &Connection) -> Result<Vec<AutoAddedRow>, StoreError> {
    let mut stmt = connection
        .prepare("SELECT planet_id, added_at, seen FROM app_auto_added ORDER BY planet_id")?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AutoAddedRow {
                planet_id: PlanetId::from(row.get::<_, String>(0)?),
                added_at: row.get(1)?,
                seen: row.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn launch_counts_since(
    connection: &Connection,
    since_ms: i64,
) -> Result<HashMap<PlanetId, usize>, StoreError> {
    let mut stmt = connection.prepare(
        "SELECT planet_id, count(*) FROM app_launches WHERE launched_at >= ?1 GROUP BY planet_id",
    )?;
    let rows = stmt.query_map([since_ms.max(0)], |row| {
        let id: String = row.get(0)?;
        let count: i64 = row.get(1)?;
        Ok((PlanetId::from(id), usize::try_from(count).unwrap_or(0)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Records one launch of an app planet and adds it to `app_auto_added` (with `seen = 0`) once it
/// reaches `MIN_LAUNCHES_TO_AUTO_ADD` launches in the last 14 days (if `auto_add` is enabled and
/// it is not already a favorite).
pub fn record_launch(
    connection: &Connection,
    planet_id: &PlanetId,
    now_ms: i64,
    auto_add: bool,
) -> Result<(), StoreError> {
    validate_app_id(planet_id)?;
    let ts = now_ms.max(0);
    connection.execute(
        "INSERT INTO app_launches (planet_id, launched_at) VALUES (?1, ?2)",
        params![planet_id.as_str(), ts],
    )?;
    if !auto_add {
        return Ok(());
    }
    let window_start = ts.saturating_sub(AUTO_ADD_WINDOW_MS);
    let recent: i64 = connection.query_row(
        "SELECT count(*) FROM app_launches WHERE planet_id = ?1 AND launched_at >= ?2",
        params![planet_id.as_str(), window_start],
        |row| row.get(0),
    )?;
    if usize::try_from(recent).unwrap_or(0) >= MIN_LAUNCHES_TO_AUTO_ADD {
        let is_fav: bool = connection.query_row(
            "SELECT exists(SELECT 1 FROM app_favorites WHERE planet_id = ?1)",
            [planet_id.as_str()],
            |row| row.get(0),
        )?;
        if !is_fav {
            connection.execute(
                "INSERT OR IGNORE INTO app_auto_added (planet_id, added_at, seen) VALUES (?1, ?2, 0)",
                params![planet_id.as_str(), ts],
            )?;
        }
    }
    Ok(())
}

/// Marks a newly auto-added app planet as seen so its one-time "new" marker clears.
pub fn mark_seen(connection: &Connection, planet_id: &PlanetId) -> Result<bool, StoreError> {
    validate_app_id(planet_id)?;
    let updated = connection.execute(
        "UPDATE app_auto_added SET seen = 1 WHERE planet_id = ?1 AND seen = 0",
        [planet_id.as_str()],
    )?;
    Ok(updated > 0)
}

/// Clears all auto-added apps and launch history while leaving user Favorites intact.
pub fn reset_auto_added(connection: &Connection) -> Result<(), StoreError> {
    connection.execute("DELETE FROM app_auto_added", [])?;
    connection.execute("DELETE FROM app_launches", [])?;
    Ok(())
}

/// Marks present app favorites as seen and prunes stale launches/favorites/auto-added rows (>30d).
pub fn touch_and_prune(
    connection: &Connection,
    present: &[PlanetId],
    now_ms: i64,
) -> Result<(), StoreError> {
    let ts = now_ms.max(0);
    connection.execute(
        "UPDATE app_favorites SET last_seen = ?1 WHERE last_seen = 0",
        [ts],
    )?;
    let mut touch = connection
        .prepare("UPDATE app_favorites SET last_seen = max(last_seen, ?1) WHERE planet_id = ?2")?;
    for id in present {
        touch.execute(params![ts, id.as_str()])?;
    }
    let cutoff = ts.saturating_sub(PRUNE_AFTER_MS);
    connection.execute(
        "DELETE FROM app_favorites WHERE last_seen > 0 AND last_seen < ?1",
        [cutoff],
    )?;
    connection.execute("DELETE FROM app_launches WHERE launched_at < ?1", [cutoff])?;
    connection.execute(
        "DELETE FROM app_auto_added
         WHERE planet_id NOT IN (SELECT planet_id FROM usage WHERE last_used >= ?1)
           AND added_at < ?1",
        [cutoff],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Db;
    use super::*;
    use crate::providers::fake::planet;

    const DAY: i64 = 24 * 60 * 60 * 1000;

    fn app(slug: &str) -> PlanetSpec {
        planet("apps", slug)
    }

    fn pid(slug: &str) -> PlanetId {
        PlanetId::from(format!("apps:{slug}"))
    }

    #[test]
    fn non_app_planet_ids_are_refused() {
        let db = Db::open_in_memory().unwrap();
        for bad in ["git:repo", "skills:check", "apps:", "no-colon"] {
            let id = PlanetId::from(bad);
            assert!(matches!(
                db.transaction(|c| add_favorite(c, &id, 100)),
                Err(StoreError::Invalid(_))
            ));
            assert!(matches!(
                db.transaction(|c| remove_favorite(c, &id)),
                Err(StoreError::Invalid(_))
            ));
            assert!(matches!(
                db.transaction(|c| mark_seen(c, &id)),
                Err(StoreError::Invalid(_))
            ));
        }
    }

    #[test]
    fn threshold_edges_and_14_day_window() {
        let now = 100 * DAY;
        let mut all = vec![app("two"), app("three"), app("split")];
        let mut non_app = planet("git", "repo");
        non_app.orbit = "projects".to_owned();
        all.push(non_app);

        let mut launches = HashMap::new();
        launches.insert(pid("two"), 2);
        launches.insert(pid("three"), 3);
        launches.insert(pid("split"), 1); // 2 older launches outside 14d window
        let mut usage = HashMap::new();
        usage.insert(
            pid("two"),
            Usage {
                last_used: now,
                count: 2,
            },
        );
        usage.insert(
            pid("three"),
            Usage {
                last_used: now,
                count: 3,
            },
        );
        usage.insert(
            pid("split"),
            Usage {
                last_used: now,
                count: 3,
            },
        );

        let info = select_orbit_apps(&RankInput {
            planets: &all,
            favorites: &[],
            auto_added: &[],
            launch_counts_14d: &launches,
            usage: &usage,
            hidden: &HashSet::new(),
            max_planets: 24,
            auto_add: true,
            now_ms: now,
        });
        assert!(info.favorites.is_empty());
        assert_eq!(info.frequent, [pid("three")]);
        assert_eq!(info.newly_added, [pid("three")]);
    }

    #[test]
    fn auto_added_app_stays_until_30_days_unused_then_leaves() {
        let t0 = 100 * DAY;
        let apps = vec![app("code")];
        let auto = vec![AutoAddedRow {
            planet_id: pid("code"),
            added_at: t0,
            seen: true,
        }];
        let mut usage = HashMap::new();
        usage.insert(
            pid("code"),
            Usage {
                last_used: t0,
                count: 3,
            },
        );

        let at_29d = select_orbit_apps(&RankInput {
            planets: &apps,
            favorites: &[],
            auto_added: &auto,
            launch_counts_14d: &HashMap::new(),
            usage: &usage,
            hidden: &HashSet::new(),
            max_planets: 24,
            auto_add: true,
            now_ms: t0 + 29 * DAY,
        });
        assert_eq!(at_29d.frequent, [pid("code")]);
        assert!(at_29d.newly_added.is_empty());

        let at_30d_plus = select_orbit_apps(&RankInput {
            planets: &apps,
            favorites: &[],
            auto_added: &auto,
            launch_counts_14d: &HashMap::new(),
            usage: &usage,
            hidden: &HashSet::new(),
            max_planets: 24,
            auto_add: true,
            now_ms: t0 + 30 * DAY + 1,
        });
        assert!(at_30d_plus.frequent.is_empty());
    }

    #[test]
    fn favorites_count_toward_cap_and_always_win() {
        let now = 50 * DAY;
        let apps: Vec<PlanetSpec> = (0..12).map(|i| app(&format!("a{i:02}"))).collect();
        let favorites: Vec<FavoriteRow> = (0..10)
            .map(|i| FavoriteRow {
                planet_id: pid(&format!("a{i:02}")),
                added_at: i,
            })
            .collect();
        let mut launches = HashMap::new();
        launches.insert(pid("a10"), 5);
        launches.insert(pid("a11"), 5);

        // Cap of 8 with 10 favorites: all 10 favorites win, 0 auto apps appear.
        let over_cap = select_orbit_apps(&RankInput {
            planets: &apps,
            favorites: &favorites,
            auto_added: &[],
            launch_counts_14d: &launches,
            usage: &HashMap::new(),
            hidden: &HashSet::new(),
            max_planets: 8,
            auto_add: true,
            now_ms: now,
        });
        assert_eq!(over_cap.favorites.len(), 10);
        assert!(over_cap.frequent.is_empty());

        // Cap of 11 with 10 favorites: exactly 1 auto app fits, ranked by usage weight.
        let mut usage = HashMap::new();
        usage.insert(
            pid("a10"),
            Usage {
                last_used: now - 5 * DAY,
                count: 3,
            },
        );
        usage.insert(
            pid("a11"),
            Usage {
                last_used: now,
                count: 6,
            },
        );
        let one_slot = select_orbit_apps(&RankInput {
            planets: &apps,
            favorites: &favorites,
            auto_added: &[],
            launch_counts_14d: &launches,
            usage: &usage,
            hidden: &HashSet::new(),
            max_planets: 11,
            auto_add: true,
            now_ms: now,
        });
        assert_eq!(one_slot.favorites.len(), 10);
        assert_eq!(one_slot.frequent, [pid("a11")]);
    }

    #[test]
    fn hidden_apps_are_excluded_and_ranking_is_deterministic() {
        let now = 50 * DAY;
        let apps = vec![app("z"), app("a"), app("m")];
        let favorites = vec![FavoriteRow {
            planet_id: pid("a"),
            added_at: 1,
        }];
        let mut launches = HashMap::new();
        launches.insert(pid("z"), 3);
        launches.insert(pid("m"), 3);
        let mut usage = HashMap::new();
        usage.insert(
            pid("z"),
            Usage {
                last_used: now,
                count: 3,
            },
        );
        usage.insert(
            pid("m"),
            Usage {
                last_used: now,
                count: 3,
            },
        );
        let hidden = HashSet::from([pid("a")]);

        let first = select_orbit_apps(&RankInput {
            planets: &apps,
            favorites: &favorites,
            auto_added: &[],
            launch_counts_14d: &launches,
            usage: &usage,
            hidden: &hidden,
            max_planets: 24,
            auto_add: true,
            now_ms: now,
        });
        let second = select_orbit_apps(&RankInput {
            planets: &apps,
            favorites: &favorites,
            auto_added: &[],
            launch_counts_14d: &launches,
            usage: &usage,
            hidden: &hidden,
            max_planets: 24,
            auto_add: true,
            now_ms: now,
        });
        assert_eq!(first, second);
        assert!(first.favorites.is_empty());
        // Equal weight and last_used tie-break lexicographically by planet_id.
        assert_eq!(first.frequent, [pid("m"), pid("z")]);
    }

    #[test]
    fn repo_records_launches_marks_seen_and_resets_auto_added_without_touching_favorites() {
        let db = Db::open_in_memory().unwrap();
        let t0 = 200 * DAY;
        db.transaction(|c| add_favorite(c, &pid("fav"), t0))
            .unwrap();
        for step in 0..3 {
            db.transaction(|c| record_launch(c, &pid("auto"), t0 + step * DAY, true))
                .unwrap();
        }
        let rows = db.transaction(list_auto_added).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].seen);

        assert!(db.transaction(|c| mark_seen(c, &pid("auto"))).unwrap());
        assert!(!db.transaction(|c| mark_seen(c, &pid("auto"))).unwrap());
        assert!(db.transaction(list_auto_added).unwrap()[0].seen);

        db.transaction(reset_auto_added).unwrap();
        assert!(db.transaction(list_auto_added).unwrap().is_empty());
        assert!(db
            .transaction(|c| launch_counts_since(c, 0))
            .unwrap()
            .is_empty());
        assert_eq!(db.transaction(list_favorites).unwrap().len(), 1);
    }
}
