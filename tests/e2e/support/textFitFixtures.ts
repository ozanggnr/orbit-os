// Long, unbroken, Turkish and CJK fixture planets shared by the text-fit spec and the UI-6 option captures.
import { FIXTURE_PLANETS } from './mockIpc';
import type { MockPlanet } from './mockIpc';

export const LONG_WORD = 'Süpercalifragilisticexpialidocious_unbroken_identifier_for_wrap_testing';
export const LONG_BRANCH = 'feature/ui6-text-fit-and-center-redesign-with-a-very-long-branch-name';

export function longPlanets(): readonly MockPlanet[] {
  const now = Date.now();
  return [
    ...FIXTURE_PLANETS,
    { id: 'apps:l1', providerId: 'apps', orbit: 'favorites', title: 'Internationalization and localization workbench', subtitle: 'favorites', glyph: 'settings' },
    { id: 'apps:l2', providerId: 'apps', orbit: 'favorites', title: LONG_WORD, subtitle: 'favorites', glyph: 'orbit', badge: 12345 },
    { id: 'apps:l3', providerId: 'apps', orbit: 'frequent', title: 'Çalışma Alanı Yöneticisi ve Dosya Gezgini', subtitle: 'frequent', glyph: 'monitor' },
    { id: 'apps:l4', providerId: 'apps', orbit: 'frequent', title: '東京都渋谷区の非常に長いアプリケーション名', subtitle: 'frequent', glyph: 'keyboard' },
    { id: 'git:long', providerId: 'git', orbit: 'projects', title: 'orbit-os-desktop-shell-with-an-exceptionally-long-repository-name', subtitle: `${LONG_BRANCH} · 128 modified`, badge: '128', weight: 0.95 },
    { id: 'claude:long', providerId: 'claude', orbit: 'now', title: 'Reworking the center composition so labels never collide at any size', subtitle: 'orbit-os-desktop-shell', weight: 0.9 },
    { id: 'folders:long', providerId: 'folders', orbit: 'tools', title: 'C:\\Users\\someone\\Documents\\Projects\\a-folder-with-a-very-long-name', subtitle: 'Documents', weight: 0.5 },
    { id: 'skills:long', providerId: 'skills', orbit: 'skills', title: 'internationalization-and-localization-review-workflow', subtitle: 'review', weight: 0.5 },
    { id: 'calendar:long', providerId: 'calendar', orbit: 'day', title: 'Quarterly planning and cross-team dependency review with all stakeholders', subtitle: 'Conference room 4B, second floor', badge: '12h 45m', weight: 0.85, startsAt: now + 12 * 3_600_000 + 45 * 60_000, endsAt: now + 13 * 3_600_000 + 45 * 60_000 },
    { id: 'calendar:long2', providerId: 'calendar', orbit: 'day', title: 'Gün sonu değerlendirme toplantısı', subtitle: 'Toplantı odası', weight: 0.6, startsAt: now + 3 * 3_600_000, endsAt: now + 4 * 3_600_000 },
  ];
}

export function hubNowPlanets(): readonly MockPlanet[] {
  const now = Date.now();
  return longPlanets().map((p) => (p.id === 'calendar:long' ? { ...p, startsAt: now + 15 * 60_000, endsAt: now + 45 * 60_000, badge: '15m' } : p));
}
