import { describe, expect, it } from 'vitest';
import { canRedo, canUndo, commit, createHistory, redo, undo } from './history';

describe('undo history', () => {
  it('commits, undoes, redoes, and clears future branches', () => {
    let history = createHistory('a');
    expect(canUndo(history)).toBe(false);
    history = commit(history, 'b');
    history = commit(history, 'c');
    expect(history.present).toBe('c');
    history = undo(history);
    expect(history.present).toBe('b');
    expect(canRedo(history)).toBe(true);
    history = redo(history);
    expect(history.present).toBe('c');
    history = undo(history);
    history = commit(history, 'd');
    expect(history.present).toBe('d');
    expect(canRedo(history)).toBe(false);
    expect(commit(history, history.present)).toBe(history);
  });
});
