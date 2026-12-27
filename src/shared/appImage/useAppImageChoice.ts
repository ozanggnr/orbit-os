// The `appImages` setting for any window: reads it once and follows changes. Windows other than the main one do
// not load the settings store, so this asks Rust directly through the typed client.
import { useEffect, useState } from 'react';
import { ipc } from '../../ipc/client';
import type { AppImageChoice } from './compose';

export function useAppImageChoice(): AppImageChoice {
  const [choice, setChoice] = useState<AppImageChoice>('auto');
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void ipc.events
      .onSettingsChanged((res) => {
        if (active && res.ok) setChoice(res.value.values.appImages);
      })
      .then((stop) => {
        if (active) unlisten = stop;
        else stop();
      });
    void ipc.settings.get().then((res) => {
      if (active && res.ok) setChoice(res.value.values.appImages);
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);
  return choice;
}
