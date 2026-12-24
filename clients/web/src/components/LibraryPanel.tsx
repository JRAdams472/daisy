import { useCallback, useEffect, useState } from 'react';
import type { DaisyApiClient, PatternResponse } from '../api/client';
import type { PatternDefinition } from '../types';

export interface AuthControls {
  configured: boolean;
  signedIn: boolean;
  loading: boolean;
  error: string | null;
  subject: string | null;
  signIn(): Promise<void>;
  signOut(): Promise<void>;
}

interface LibraryPanelProps {
  auth: AuthControls;
  api: DaisyApiClient | null;
  currentDefinition: PatternDefinition;
  serverPatternId: number | null;
  onOpenServerPattern(id: number, definition: PatternDefinition): void;
  onServerPatternSaved(id: number): void;
}

export function LibraryPanel(props: LibraryPanelProps) {
  const [patterns, setPatterns] = useState<PatternResponse[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!props.api || !props.auth.signedIn) return;
    setBusy(true);
    setError(null);
    try {
      setPatterns(await props.api.listPatterns());
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  }, [props.api, props.auth.signedIn]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const run = async (operation: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await operation();
      await refresh();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };

  if (!props.auth.configured) {
    return (
      <section className="panel-section" aria-labelledby="library-heading">
        <h2 id="library-heading">Library</h2>
        <div className="empty-state">
          <strong>Offline drafting</strong>
          <span>Sign-in is not configured for this development build. Projects still save locally in this browser.</span>
        </div>
      </section>
    );
  }

  return (
    <section className="panel-section" aria-labelledby="library-heading">
      <div className="panel-heading-row">
        <h2 id="library-heading">Library</h2>
        {props.auth.signedIn ? (
          <button type="button" className="button button-quiet" onClick={() => void props.auth.signOut()}>Sign out</button>
        ) : (
          <button
            type="button"
            className="button button-quiet"
            disabled={props.auth.loading}
            onClick={() => void (async () => {
              setError(null);
              try {
                await props.auth.signIn();
              } catch (caught) {
                setError(caught instanceof Error ? caught.message : String(caught));
              }
            })()}
          >
            Sign in
          </button>
        )}
      </div>
      {props.auth.loading ? (
        <div className="empty-state" aria-live="polite">
          <strong>Checking sign-in</strong>
          <span>Daisy is restoring the browser sign-in session.</span>
        </div>
      ) : !props.auth.signedIn ? (
        <div className="empty-state">
          <strong>Private copies live online</strong>
          <span>Sign in to save, open, update, or delete private pattern copies.</span>
        </div>
      ) : (
        <>
          <div className="signed-in-note">Signed in{props.auth.subject ? ` as ${props.auth.subject.slice(0, 10)}...` : ''}</div>
          <button
            type="button"
            className="button button-primary library-save"
            disabled={busy}
            onClick={() => void run(async () => {
              if (!props.api) throw new Error('The Daisy API is not configured');
              const saved = props.serverPatternId
                ? await props.api.updatePattern(props.serverPatternId, props.currentDefinition)
                : await props.api.createPattern(props.currentDefinition);
              props.onServerPatternSaved(saved.id);
            })}
          >
            {props.serverPatternId ? 'Update private copy' : 'Save private copy'}
          </button>
          {props.serverPatternId ? (
            <button
              type="button"
              className="button button-quiet library-save-new"
              disabled={busy}
              onClick={() => void run(async () => {
                if (!props.api) throw new Error('The Daisy API is not configured');
                const saved = await props.api.createPattern(props.currentDefinition);
                props.onServerPatternSaved(saved.id);
              })}
            >
              Save as new copy
            </button>
          ) : null}
          <div className="library-list" aria-live="polite">
            {busy && patterns.length === 0 ? <div className="panel-note">Loading patterns...</div> : null}
            {!busy && patterns.length === 0 ? <div className="panel-note">No library patterns are available yet.</div> : null}
            {patterns.map((pattern) => (
              <article key={pattern.id} className="library-item">
                <div>
                  <strong>{pattern.name}</strong>
                  <span className={`status-badge status-${pattern.status}`}>{pattern.status}</span>
                </div>
                <div className="button-row">
                  <button type="button" className="button button-quiet" disabled={busy} onClick={() => props.onOpenServerPattern(pattern.id, pattern.definition)}>
                    Open
                  </button>
                  {pattern.status === 'private' ? (
                    <button
                      type="button"
                      className="button button-quiet danger"
                      disabled={busy}
                      onClick={() => void run(async () => {
                        if (!props.api) throw new Error('The Daisy API is not configured');
                        await props.api.deletePattern(pattern.id);
                      })}
                    >
                      Delete
                    </button>
                  ) : null}
                </div>
              </article>
            ))}
          </div>
        </>
      )}
      {(error ?? props.auth.error) ? <div className="error-text" role="alert">{error ?? props.auth.error}</div> : null}
    </section>
  );
}
