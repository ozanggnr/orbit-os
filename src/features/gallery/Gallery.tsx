import { useState } from 'react';
import type { ReactElement, ReactNode } from 'react';
import { useToastStore } from '../../state/toast.store';
import { Calendar, ChevronDown, GitBranch, Monitor, Moon, Orbit, Settings, Sun, TriangleAlert } from '../../ui/icons';
import {
  Badge,
  Button,
  Dialog,
  IconButton,
  Input,
  Kbd,
  Menu,
  Panel,
  SegmentedControl,
  Select,
  Switch,
  Tooltip,
} from '../../ui/primitives';
import type { BadgeTone, ButtonVariant, DemoState } from '../../ui/primitives';
import { SafeModeBanner } from '../safe-mode';
import styles from './Gallery.module.css';

type GalleryTheme = 'dark' | 'light';

const VARIANTS: readonly ButtonVariant[] = ['primary', 'secondary', 'ghost', 'danger'];
const STATES: ReadonlyArray<DemoState | undefined> = [undefined, 'hover', 'pressed', 'focus'];
const TONES: readonly BadgeTone[] = ['neutral', 'accent', 'success', 'warning', 'danger', 'info'];
const SEGMENTS = [
  { value: 'one', label: 'Daily' },
  { value: 'two', label: 'Weekly' },
  { value: 'three', label: 'Monthly' },
] as const;
const SELECT_OPTIONS = [
  { value: 'engineer', label: 'Engineer' },
  { value: 'business', label: 'Business' },
] as const;

function Block({ title, children }: { readonly title: string; readonly children: ReactNode }): ReactElement {
  return (
    <section className={styles['block']}>
      <h3 className={styles['blockTitle']}>{title}</h3>
      <div className={styles['row']}>{children}</div>
    </section>
  );
}

function stateName(state: DemoState | undefined): string {
  return state ?? 'default';
}

function GalleryColumn({ theme }: { readonly theme: GalleryTheme }): ReactElement {
  const [on, setOn] = useState(true);
  const [segment, setSegment] = useState<string>('two');
  const [selectValue, setSelectValue] = useState<'engineer' | 'business'>('engineer');
  const [dialogOpen, setDialogOpen] = useState(false);
  const push = useToastStore((state) => state.push);

  return (
    <section data-theme={theme} className={styles['column']} aria-label={`${theme} theme`}>
      <h2 className={styles['columnTitle']}>{theme === 'dark' ? 'Dark' : 'Light'}</h2>

      {VARIANTS.map((variant) => (
        <Block key={variant} title={`Button: ${variant}`}>
          {STATES.map((state) => (
            <Button key={stateName(state)} variant={variant} demoState={state}>
              {stateName(state)}
            </Button>
          ))}
          <Button variant={variant} disabled>
            disabled
          </Button>
          <Button variant={variant} size="sm" icon={<Orbit aria-hidden="true" size={16} />}>
            small
          </Button>
        </Block>
      ))}

      <Block title="IconButton">
        <IconButton icon={Settings} label={`Settings (${theme})`} />
        <IconButton icon={Sun} label={`Light (${theme})`} demoState="hover" tooltip={false} />
        <IconButton icon={Moon} label={`Dark (${theme})`} demoState="focus" tooltip={false} />
        <IconButton icon={Orbit} label={`Disabled (${theme})`} disabled tooltip={false} />
      </Block>

      <Block title="Switch">
        <Switch label="Enabled" checked={on} onCheckedChange={setOn} />
        <Switch label="Off" checked={false} onCheckedChange={() => undefined} demoState="hover" />
        <Switch label="Focused" checked onCheckedChange={() => undefined} demoState="focus" />
        <Switch label="Disabled" description="Arrives later." checked={false} disabled onCheckedChange={() => undefined} />
      </Block>

      <Block title="SegmentedControl">
        <SegmentedControl ariaLabel={`Range (${theme})`} options={SEGMENTS} value={segment} onValueChange={setSegment} />
        <SegmentedControl ariaLabel={`Disabled range (${theme})`} options={SEGMENTS} value="one" onValueChange={() => undefined} disabled />
      </Block>

      <Block title="Select and Input">
        <Select label="Mode" value={selectValue} options={SELECT_OPTIONS} onValueChange={setSelectValue} hint="Pick a mode." />
        <Select label="Disabled select" value="engineer" options={SELECT_OPTIONS} onValueChange={() => undefined} disabled />
        <Input label="Name" placeholder="Orbit" hint="Shown in the hub." />
        <Input label="Hovered" demoState="hover" defaultValue="Hover" />
        <Input label="Focused" demoState="focus" defaultValue="Focus" />
        <Input label="With error" defaultValue="Bad" error="That value is not allowed." />
        <Input label="Disabled input" defaultValue="Locked" disabled />
      </Block>

      <Block title="Panel">
        <Panel>Flat</Panel>
        <Panel material="glass" elevation={1}>
          Glass, elevation 1
        </Panel>
        <Panel elevation={2}>Elevation 2</Panel>
        <Panel elevation={3}>Elevation 3</Panel>
      </Block>

      <Block title="Menu, Tooltip, Dialog, Toast">
        <Menu
          trigger={
            <>
              Actions <ChevronDown aria-hidden="true" size={16} />
            </>
          }
          ariaLabel={`Actions (${theme})`}
          items={[
            { id: 'open', label: 'Open', onSelect: () => push({ title: 'Open chosen' }) },
            { id: 'pin', label: 'Pin', onSelect: () => push({ title: 'Pinned', tone: 'success' }) },
            { id: 'locked', label: 'Locked', disabled: true, onSelect: () => undefined },
            { id: 'remove', label: 'Remove', danger: true, onSelect: () => push({ title: 'Removed', tone: 'warning' }) },
          ]}
        />
        <Tooltip content="Tooltip text" forceOpen>
          <Button>Tooltip</Button>
        </Tooltip>
        <Button onClick={() => setDialogOpen(true)}>Open dialog</Button>
        <Button onClick={() => push({ title: 'Saved', description: 'Your change was stored.', tone: 'success' })}>Toast</Button>
        <Button
          variant="danger"
          icon={<TriangleAlert aria-hidden="true" size={16} />}
          onClick={() => push({ title: 'Failed', description: 'Try again.', tone: 'danger' })}
        >
          Error toast
        </Button>
        <Dialog
          open={dialogOpen}
          onClose={() => setDialogOpen(false)}
          title="Dialog title"
          description="Focus is trapped here until you close it."
          footer={
            <>
              <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
              <Button variant="primary" onClick={() => setDialogOpen(false)}>
                Confirm
              </Button>
            </>
          }
        />
      </Block>

      <Block title="Badge, Kbd">
        {TONES.map((tone) => (
          <Badge key={tone} tone={tone}>
            {tone}
          </Badge>
        ))}
        <Kbd keys="Ctrl+Alt+Space" />
      </Block>

      <Block title="Safe-mode banner">
        <SafeModeBanner reason="flag" />
      </Block>

      <Block title="Domain chips & mono readout">
        <span className={styles['chipEng']}>
          <GitBranch size={12} aria-hidden="true" />
          v2 · Engineering
        </span>
        <span className={styles['chipTime']}>
          <Calendar size={12} aria-hidden="true" />
          09:30 · Day ring
        </span>
        <span className={styles['chipTool']}>
          <Monitor size={12} aria-hidden="true" />
          Apps · Tools
        </span>
      </Block>
    </section>
  );
}

/** Dev-only component gallery: every primitive in every state, both themes side by side. */
export function Gallery(): ReactElement {
  return (
    <main className={styles['page']}>
      <h1 className={styles['title']}>Orbit OS component gallery</h1>
      <div className={styles['columns']}>
        <GalleryColumn theme="dark" />
        <GalleryColumn theme="light" />
      </div>
    </main>
  );
}
