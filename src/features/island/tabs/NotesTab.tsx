// Notes tab: plain-text local scratchpad backed by SQLite (max 200 notes, 20,000 chars each).
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../../ipc/client';
import type { Note } from '../../../ipc/generated';
import { Plus, Trash2 } from '../../../ui/icons';
import { MAX_NOTE_CHARS, noteTitleFromBody } from '../islandMachine';
import { IslandSkeleton } from './IslandStates';
import styles from './IslandTabs.module.css';

export interface NotesTabProps {
  readonly onFocusInput: () => void;
}

const SAVE_DEBOUNCE_MS = 450;

interface SidebarProps {
  readonly notes: readonly Note[];
  readonly selectedId: string | null;
  readonly creatingNew: boolean;
  readonly loading: boolean;
  readonly onNew: () => void;
  readonly onSelect: (note: Note) => void;
}

function NotesSidebar({ notes, selectedId, creatingNew, loading, onNew, onSelect }: SidebarProps): ReactElement {
  return (
    <div className={styles['notesSidebar']}>
      <button type="button" className={styles['actionBtn']} data-tone="primary" onClick={onNew}>
        <Plus size={16} aria-hidden="true" />
        <span>New note</span>
      </button>
      {loading && notes.length === 0 ? (
        <IslandSkeleton label="Loading notes" rows={3} />
      ) : notes.length === 0 ? (
        <p className={styles['stateHint']}>No notes yet.</p>
      ) : (
        <ul className={styles['notesList']} aria-label="Saved notes">
          {notes.map((note) => (
            <li key={note.id}>
              <button
                type="button"
                className={styles['noteItemBtn']}
                title={noteTitleFromBody(note.body)}
                data-selected={!creatingNew && note.id === selectedId}
                onClick={() => onSelect(note)}
              >
                {noteTitleFromBody(note.body)}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

interface EditorProps {
  readonly draft: string;
  readonly error: string | null;
  readonly onRetry: () => void;
  readonly canDelete: boolean;
  readonly confirmDelete: boolean;
  readonly onRequestDelete: () => void;
  readonly onCancelDelete: () => void;
  readonly onConfirmDelete: () => void;
  readonly onFocusInput: () => void;
  readonly onChange: (body: string) => void;
  readonly onBlur: () => void;
}

function NotesEditor({
  draft,
  error,
  onRetry,
  canDelete,
  confirmDelete,
  onRequestDelete,
  onCancelDelete,
  onConfirmDelete,
  onFocusInput,
  onChange,
  onBlur,
}: EditorProps): ReactElement {
  return (
    <div className={styles['notesEditorCol']}>
      {error ? (
        <div role="alert" className={styles['errorBannerRow']}>
          <span>{error}</span>
          <button type="button" className={styles['actionBtn']} onClick={onRetry}>
            Retry
          </button>
        </div>
      ) : null}
      <div className={styles['notesToolbar']}>
        <span className={styles['noteMeta']}>
          {draft.length}/{MAX_NOTE_CHARS}
        </span>
        {canDelete ? (
          confirmDelete ? (
            <div className={styles['inputBar']}>
              <button type="button" className={styles['actionBtn']} data-tone="danger" onClick={onConfirmDelete}>
                Confirm delete
              </button>
              <button type="button" className={styles['actionBtn']} onClick={onCancelDelete}>
                Cancel
              </button>
            </div>
          ) : (
            <button type="button" className={styles['actionBtn']} aria-label="Delete note" onClick={onRequestDelete}>
              <Trash2 size={16} aria-hidden="true" />
              <span>Delete</span>
            </button>
          )
        ) : null}
      </div>
      <textarea
        className={styles['noteTextarea']}
        aria-label="Note text"
        placeholder="Start typing a plain-text note…"
        maxLength={MAX_NOTE_CHARS}
        value={draft}
        onFocus={onFocusInput}
        onClick={onFocusInput}
        onChange={(e) => onChange(e.target.value)}
        onBlur={onBlur}
      />
    </div>
  );
}

export function NotesTab({ onFocusInput }: NotesTabProps): ReactElement {
  const [notes, setNotes] = useState<readonly Note[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [creatingNew, setCreatingNew] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const timerRef = useRef<number | null>(null);
  const pendingRef = useRef<{ readonly body: string; readonly id: string | null } | null>(null);

  const applyList = useCallback((rows: readonly Note[], selectId?: string | null): void => {
    setLoading(false);
    setError(null);
    setNotes(rows);
    if (creatingNew) return;
    const match = rows.find((n) => n.id === (selectId === undefined ? selectedId : selectId)) ?? rows[0] ?? null;
    setSelectedId(match?.id ?? null);
    setDraft(match?.body ?? '');
  }, [creatingNew, selectedId]);

  const load = useCallback(async (selectId?: string | null): Promise<void> => {
    const res = await ipc.notes.list();
    if (!res.ok) {
      setLoading(false);
      setError(res.error.message);
      return;
    }
    applyList(res.value, selectId);
  }, [applyList]);

  useEffect(() => {
    let stop: (() => void) | undefined;
    let active = true;
    const refresh = (): void => {
      void ipc.notes.list().then((res) => {
        if (!active) return;
        if (!res.ok) { setLoading(false); setError(res.error.message); }
        else applyList(res.value);
      });
    };
    refresh();
    void ipc.events.onNotesChanged(() => { if (active) refresh(); }).then((fn) => {
      if (active) stop = fn;
      else fn();
    }).catch(() => undefined);
    return () => {
      active = false;
      stop?.();
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    };
  }, [applyList]);

  // UI-4 Step 0: the island unmounts tab content after collapsing, so a pending debounced save is
  // written on unmount (fire-and-forget, no state updates on an unmounted component).
  useEffect(() => {
    return () => {
      const pending = pendingRef.current;
      pendingRef.current = null;
      if (pending === null) return;
      if (pending.id === null) {
        if (pending.body.trim().length > 0) void ipc.notes.create(pending.body);
      } else {
        void ipc.notes.update(pending.id, pending.body);
      }
    };
  }, []);

  const flushSave = useCallback(async (body: string, id: string | null): Promise<void> => {
    pendingRef.current = null;
    if (id === null) {
      if (body.trim().length === 0) return;
      const created = await ipc.notes.create(body);
      if (!created.ok) { setError(created.error.message); return; }
      setCreatingNew(false);
      setSelectedId(created.value.id);
      await load(created.value.id);
    } else {
      const updated = await ipc.notes.update(id, body);
      if (!updated.ok) { setError(updated.error.message); return; }
      await load(updated.value?.id ?? null);
    }
  }, [load]);

  const flushPending = (): void => {
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    timerRef.current = null;
    const pending = pendingRef.current;
    if (pending !== null) void flushSave(pending.body, pending.id);
  };

  const handleDraftChange = (next: string): void => {
    setDraft(next);
    setConfirmDelete(false);
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    const idAtEdit = creatingNew ? null : selectedId;
    pendingRef.current = { body: next, id: idAtEdit };
    timerRef.current = window.setTimeout(() => { void flushSave(next, idAtEdit); }, SAVE_DEBOUNCE_MS);
  };

  const handleDelete = async (): Promise<void> => {
    if (selectedId === null) return;
    const res = await ipc.notes.delete(selectedId);
    setConfirmDelete(false);
    if (!res.ok) { setError(res.error.message); return; }
    setCreatingNew(false);
    setSelectedId(null);
    setDraft('');
    await load(null);
  };

  return (
    <div className={styles['notesSplit']} data-testid="island-tab-notes">
      <NotesSidebar
        notes={notes}
        selectedId={selectedId}
        creatingNew={creatingNew}
        loading={loading}
        onNew={() => {
          flushPending();
          setCreatingNew(true); setSelectedId(null); setDraft(''); setConfirmDelete(false); onFocusInput();
        }}
        onSelect={(note) => {
          flushPending();
          setCreatingNew(false); setSelectedId(note.id); setDraft(note.body); setConfirmDelete(false);
        }}
      />
      <NotesEditor
        draft={draft}
        error={error}
        onRetry={() => {
          setLoading(true);
          setError(null);
          void load();
        }}
        canDelete={selectedId !== null && !creatingNew}
        confirmDelete={confirmDelete}
        onRequestDelete={() => setConfirmDelete(true)}
        onCancelDelete={() => setConfirmDelete(false)}
        onConfirmDelete={() => void handleDelete()}
        onFocusInput={onFocusInput}
        onChange={handleDraftChange}
        onBlur={() => {
          if (timerRef.current === null) return;
          window.clearTimeout(timerRef.current);
          timerRef.current = null;
          void flushSave(draft, creatingNew ? null : selectedId);
        }}
      />
    </div>
  );
}

export default NotesTab;
