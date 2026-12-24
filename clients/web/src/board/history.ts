export interface History<T> {
  present: T;
  past: T[];
  future: T[];
}

export function createHistory<T>(present: T): History<T> {
  return { present, past: [], future: [] };
}

export function commit<T>(history: History<T>, next: T, limit = 100): History<T> {
  if (Object.is(history.present, next)) return history;
  return {
    present: next,
    past: [...history.past.slice(-(limit - 1)), history.present],
    future: [],
  };
}

export function undo<T>(history: History<T>): History<T> {
  if (history.past.length === 0) return history;
  const previous = history.past[history.past.length - 1];
  return {
    present: previous,
    past: history.past.slice(0, -1),
    future: [history.present, ...history.future],
  };
}

export function redo<T>(history: History<T>): History<T> {
  if (history.future.length === 0) return history;
  const [next, ...rest] = history.future;
  return {
    present: next,
    past: [...history.past, history.present],
    future: rest,
  };
}

export function canUndo<T>(history: History<T>): boolean {
  return history.past.length > 0;
}

export function canRedo<T>(history: History<T>): boolean {
  return history.future.length > 0;
}
