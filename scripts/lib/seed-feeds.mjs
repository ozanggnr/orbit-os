// Measurement helper (UI-7a): puts fake calendar feeds into a throwaway data directory so the resting cost of
// "feeds configured" can be measured without any network access. Each feed gets a cached set of events, a
// last-ok time of now (the first refresh is therefore 15 minutes away, after the measurement) and a throwaway
// credential-store entry whose address is on the reserved `.invalid` domain. The entries are removed afterwards.
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const DAY_MS = 86_400_000;

function feedId(index) {
  return `7e57feed0000000${index}`.slice(0, 16);
}

function fakeEvents(feed, count, now) {
  return Array.from({ length: count }, (_, i) => ({
    uid: `fake-${feed}-${i}`,
    title: `Fake event ${i}`,
    location: null,
    all_day: false,
    date: null,
    starts_at: now + (i - 20) * 3_600_000,
    ends_at: now + (i - 20) * 3_600_000 + 1_800_000,
    link: null,
  }));
}

/** Seeds `count` feeds into `<dataDir>/orbit.db` and the credential store. Returns the feed ids. */
export function seedFeeds(dataDir, count, eventsPerFeed = 300) {
  const now = Date.now();
  const db = new DatabaseSync(join(dataDir, 'orbit.db'));
  const ids = [];
  try {
    for (let i = 0; i < count; i += 1) {
      const id = feedId(i);
      ids.push(id);
      db.prepare('INSERT INTO calendar_feeds (id, name, enabled, position, added_at, last_ok_at, event_count) VALUES (?, ?, 1, ?, ?, ?, ?)').run(
        id, `Fake feed ${i + 1}`, i, now - DAY_MS, now, eventsPerFeed,
      );
      db.prepare('INSERT INTO feed_cache (feed_id, json) VALUES (?, ?)').run(id, JSON.stringify(fakeEvents(id, eventsPerFeed, now)));
      execFileSync('cmdkey', [`/generic:OrbitOS:ics:${id}`, '/user:orbit', `/pass:https://feeds${i}.invalid/private.ics`], { stdio: 'ignore' });
    }
  } finally {
    db.close();
  }
  return ids;
}

export function removeFeedCredentials(ids) {
  for (const id of ids) {
    try {
      execFileSync('cmdkey', [`/delete:OrbitOS:ics:${id}`], { stdio: 'ignore' });
    } catch {
      // already gone
    }
  }
}
