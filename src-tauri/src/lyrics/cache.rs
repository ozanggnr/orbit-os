//! The in-memory lyrics cache (UI-8c, ADR-0040): a small LRU keyed by a hash of the normalised track, plus a
//! short-lived "nothing found" memory. It lives in RAM only. Nothing here is written to disk or SQLite, and
//! the key is a digest, so a memory dump of the key set does not read like a listening history.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::client::Track;

/// Tracks whose lengths round to the same two seconds share an entry.
const DURATION_BUCKET_S: u32 = 2;

/// A digest of artist, title, album and length bucket, each lowercased with spaces collapsed.
pub fn cache_key(track: &Track) -> String {
    let mut hash = Sha256::new();
    for part in [&track.artist, &track.title, &track.album] {
        hash.update(normalise(part).as_bytes());
        hash.update([0x1f]);
    }
    let bucket = track.duration_s.map_or(0, |seconds| {
        seconds.saturating_add(DURATION_BUCKET_S / 2) / DURATION_BUCKET_S + 1
    });
    hash.update(bucket.to_le_bytes());
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Least-recently-used map with a fixed capacity. The front is the most recent entry.
pub struct Lru<V> {
    capacity: usize,
    entries: VecDeque<(String, V)>,
}

impl<V: Clone> Lru<V> {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::new(),
        }
    }

    pub fn get(&mut self, key: &str) -> Option<V> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(at)?;
        let value = entry.1.clone();
        self.entries.push_front(entry);
        Some(value)
    }

    pub fn insert(&mut self, key: String, value: V) {
        self.entries.retain(|(k, _)| *k != key);
        self.entries.push_front((key, value));
        self.entries.truncate(self.capacity);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Keys that were looked up without a result, and when. They expire after `ttl`.
#[derive(Default)]
pub struct Misses {
    at: HashMap<String, Instant>,
}

impl Misses {
    pub fn is_recent(&mut self, key: &str, ttl: Duration) -> bool {
        match self.at.get(key) {
            Some(when) if when.elapsed() < ttl => true,
            Some(_) => {
                self.at.remove(key);
                false
            }
            None => false,
        }
    }

    pub fn insert(&mut self, key: String) {
        // A bounded map: a long session of unknown tracks must not grow without limit.
        if self.at.len() >= 256 {
            self.at.clear();
        }
        self.at.insert(key, Instant::now());
    }

    pub fn clear(&mut self) {
        self.at.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, seconds: Option<u32>) -> Track {
        Track {
            title: title.to_owned(),
            artist: "The  Band".to_owned(),
            album: "Album".to_owned(),
            duration_s: seconds,
        }
    }

    #[test]
    fn the_key_ignores_case_and_spacing_and_shares_a_two_second_bucket() {
        let a = cache_key(&track("Song", Some(200)));
        assert_eq!(a, cache_key(&track("  SONG ", Some(200))));
        assert_eq!(a, cache_key(&track("song", Some(199))));
        assert_ne!(a, cache_key(&track("Song", Some(210))));
        assert_ne!(a, cache_key(&track("Other", Some(200))));
        assert_ne!(cache_key(&track("Song", None)), a);
        assert_eq!(a.len(), 64);
        assert!(!a.contains("song"));
    }

    #[test]
    fn the_least_recently_used_entry_goes_first() {
        let mut lru: Lru<u32> = Lru::new(2);
        lru.insert("a".into(), 1);
        lru.insert("b".into(), 2);
        assert_eq!(lru.get("a"), Some(1));
        lru.insert("c".into(), 3);
        assert_eq!(lru.get("b"), None);
        assert_eq!(lru.get("a"), Some(1));
        assert_eq!(lru.get("c"), Some(3));
        assert_eq!(lru.len(), 2);
        lru.insert("c".into(), 4);
        assert_eq!(lru.len(), 2);
        assert_eq!(lru.get("c"), Some(4));
        lru.clear();
        assert_eq!(lru.len(), 0);
    }

    #[test]
    fn a_miss_expires() {
        let mut misses = Misses::default();
        misses.insert("k".into());
        assert!(misses.is_recent("k", Duration::from_secs(60)));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!misses.is_recent("k", Duration::from_millis(5)));
        assert!(!misses.is_recent("k", Duration::from_secs(60)));
    }
}
