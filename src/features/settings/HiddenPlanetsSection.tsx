import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { HiddenPlanet } from '../../ipc/generated';
import { usePlanetsStore } from '../../state/planets.store';
import { Button } from '../../ui/primitives';
import styles from './Settings.module.css';

export function HiddenPlanetsSection(): ReactElement {
  const [hidden, setHidden] = useState<readonly HiddenPlanet[]>([]);
  const [error, setError] = useState<string | null>(null);
  const reloadPlanets = usePlanetsStore((state) => state.load);

  useEffect(() => {
    let active = true;
    void ipc.planets.hidden().then((result) => {
      if (!active) return;
      if (result.ok) {
        setHidden(result.value);
        setError(null);
      } else {
        setError(result.error.message);
      }
    });
    return () => {
      active = false;
    };
  }, []);

  const unhide = async (planetId: string): Promise<void> => {
    const result = await ipc.planets.unhide(planetId);
    if (!result.ok) {
      setError(result.error.message);
      return;
    }
    setHidden((current) => current.filter((item) => item.planetId !== planetId));
    void reloadPlanets();
  };

  return (
    <div className={styles['section']}>
      <h2 id="settings-hidden" className={styles['heading']}>
        Hidden planets
      </h2>
      {error ? (
        <p role="alert" className={styles['error']}>
          {error}
        </p>
      ) : null}
      {hidden.length === 0 ? (
        <p className={styles['note']}>No hidden planets.</p>
      ) : (
        <ul className={styles['list']}>
          {hidden.map((planet) => (
            <li key={planet.planetId} className={styles['row']}>
              <span>
                {planet.title} <span className={styles['note']}>({planet.orbit})</span>
              </span>
              <Button size="sm" variant="ghost" onClick={() => void unhide(planet.planetId)}>
                Unhide
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
