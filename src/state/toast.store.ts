// Toast queue. UI chrome state; rendered by ui/primitives/toast.
import { create } from 'zustand';

export type ToastTone = 'neutral' | 'success' | 'warning' | 'danger';

export interface Toast {
  readonly id: number;
  readonly tone: ToastTone;
  readonly title: string;
  readonly description?: string;
}

export interface ToastInput {
  readonly tone?: ToastTone;
  readonly title: string;
  readonly description?: string;
}

/** Newest toasts win; older ones drop off so the region never grows without bound. */
export const MAX_TOASTS = 4;

export interface ToastState {
  readonly toasts: readonly Toast[];
  readonly push: (input: ToastInput) => number;
  readonly dismiss: (id: number) => void;
  readonly clear: () => void;
}

let nextId = 1;

export const useToastStore = create<ToastState>()((set) => ({
  toasts: [],
  push: (input) => {
    const id = nextId;
    nextId += 1;
    const toast: Toast = {
      id,
      tone: input.tone ?? 'neutral',
      title: input.title,
      ...(input.description === undefined ? {} : { description: input.description }),
    };
    set((state) => ({ toasts: [...state.toasts, toast].slice(-MAX_TOASTS) }));
    return id;
  },
  dismiss: (id) => set((state) => ({ toasts: state.toasts.filter((toast) => toast.id !== id) })),
  clear: () => set({ toasts: [] }),
}));
