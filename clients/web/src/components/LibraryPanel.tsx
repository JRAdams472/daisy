import { useCallback, useEffect, useState } from 'react';
import type { DaisyApiClient, DeltaResponse, PatternResponse, ProposalResponse, ServerDeltaReference, ServerPatternReference } from '../api/client';
import type { PatternDefinition, Vec2 } from '../types';

export interface AuthControls {
  configured: boolean;
  signedIn: boolean;
  loading: boolean;
  error: string | null;
  subject: string | null;
  isAdmin: boolean;
  signIn(): Promise<void>;
  signOut(): Promise<void>;
}

export interface LibraryPanelProps {
  auth: AuthControls;
  api: DaisyApiClient | null;
  currentDefinition: PatternDefinition;
  currentPointDeltas: Record<string, Vec2>;
  serverPatternId: number | null;
  serverPattern: ServerPatternReference | null;
  serverDelta: ServerDeltaReference | null;
  onOpenServerPattern(pattern: PatternResponse, pointDeltas: Record<string, Vec2>, delta: DeltaResponse | null): void;
  onServerPatternSaved(pattern: PatternResponse): void;
  onDeltaStateChange(delta: DeltaResponse | null): void;
  onDiscardDeltas(): void;
}

function isCanonical(pattern: ServerPatternReference): boolean {
  return pattern.ownerUserId === null && pattern.status === 'approved';
}

export function LibraryPanel(props: LibraryPanelProps) {
  const [patterns, setPatterns] = useState<PatternResponse[]>([]);
  const [submissions, setSubmissions] = useState<PatternResponse[]>([]);
  const [proposals, setProposals] = useState<ProposalResponse[]>([]);
  const [rejectReasons, setRejectReasons] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!props.api || !props.auth.signedIn) return;
    setBusy(true);
    setError(null);
    try {
      const patternRows = await props.api.listPatterns();
      setPatterns(patternRows);
      if (props.auth.isAdmin) {
        const [submissionRows, proposalRows] = await Promise.all([
          props.api.listSubmissionQueue(),
          props.api.listProposalQueue(),
        ]);
        setSubmissions(submissionRows);
        setProposals(proposalRows);
      } else {
        setSubmissions([]);
        setProposals([]);
      }
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  }, [props.api, props.auth.signedIn, props.auth.isAdmin]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const run = async (operation: () => Promise<string | void>) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const message = await operation();
      await refresh();
      if (message) setNotice(message);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };

  const requireApi = () => {
    if (!props.api) throw new Error('The Daisy API is not configured');
    return props.api;
  };

  const openPattern = (pattern: PatternResponse) => void run(async () => {
    const api = requireApi();
    const freshPattern = isCanonical(pattern) ? await api.getPattern(pattern.id) : pattern;
    const delta = isCanonical(freshPattern) ? await api.getPatternDelta(freshPattern.id) : null;
    props.onOpenServerPattern(freshPattern, delta?.pointDeltas ?? {}, delta);
    return isCanonical(freshPattern)
      ? 'Canonical pattern opened before applying your saved alterations'
      : 'Private copy opened';
  });

  const canonicalOpen = props.serverPattern ? isCanonical(props.serverPattern) : false;
  const linkedPersonalCopy = !props.serverPattern && props.serverPatternId !== null;
  const personalOpen = (props.serverPattern ? props.serverPattern.ownerUserId !== null : false) || linkedPersonalCopy;
  const deltaCount = Object.keys(props.currentPointDeltas).length;
  const canonicalPatterns = patterns.filter(isCanonical);
  const personalPatterns = patterns.filter((pattern) => pattern.ownerUserId !== null);

  const saveCurrentCopy = () => void run(async () => {
    const api = requireApi();
    const updateId = props.serverPattern && props.serverPattern.ownerUserId !== null ? props.serverPattern.id : props.serverPatternId;
    const saved = personalOpen && updateId !== null && updateId !== undefined
      ? await api.updatePattern(updateId, props.currentDefinition)
      : await api.createPattern(props.currentDefinition);
    props.onServerPatternSaved(saved);
    return personalOpen ? 'Private copy updated' : 'Private copy saved';
  });

  const saveAsNewCopy = () => void run(async () => {
    const api = requireApi();
    const saved = await api.createPattern(props.currentDefinition);
    props.onServerPatternSaved(saved);
    return 'Saved as a new private copy';
  });

  const saveDelta = (rebase: boolean) => void run(async () => {
    const api = requireApi();
    if (!props.serverPattern || !canonicalOpen) throw new Error('Open an approved canonical pattern first');
    const saved = await api.putPatternDelta(props.serverPattern.id, props.currentPointDeltas);
    props.onDeltaStateChange(saved);
    return rebase ? 'Alterations rebased onto the current canonical pattern' : 'Alteration overlay saved';
  });

  const discardDelta = () => void run(async () => {
    const api = requireApi();
    if (!props.serverPattern || !canonicalOpen) throw new Error('Open an approved canonical pattern first');
    if (props.serverDelta) await api.deletePatternDelta(props.serverPattern.id);
    props.onDiscardDeltas();
    return 'Alteration overlay discarded';
  });

  const proposeEdit = () => void run(async () => {
    const api = requireApi();
    if (!props.serverPattern || !canonicalOpen) throw new Error('Open an approved canonical pattern first');
    await api.createProposal(props.serverPattern.id, props.currentDefinition);
    return 'Edit proposal sent for administrator review';
  });

  const rejectInput = (kind: 'submission' | 'proposal', id: number, label: string, reject: (reason: string) => Promise<void>) => {
    const key = `${kind}-${id}`;
    const reason = rejectReasons[key] ?? '';
    return (
      <div className="reject-row">
        <input
          value={reason}
          maxLength={1000}
          aria-label={`Reject reason for ${label}`}
          placeholder="Reason required"
          onChange={(event) => setRejectReasons((current) => ({ ...current, [key]: event.target.value }))}
        />
        <button
          type="button"
          className="button button-quiet danger"
          disabled={busy || !reason.trim()}
          onClick={() => void run(async () => {
            await reject(reason.trim());
            setRejectReasons((current) => ({ ...current, [key]: '' }));
            return 'Rejected with the reason preserved';
          })}
        >
          Reject
        </button>
      </div>
    );
  };

  const renderPattern = (pattern: PatternResponse) => (
    <article key={pattern.id} className="library-item">
      <div>
        <strong>{pattern.name}</strong>
        <span className={`status-badge status-${pattern.status}`}>{pattern.status}</span>
      </div>
      {pattern.rejectReason ? <div className="warning-text">Rejected: {pattern.rejectReason}</div> : null}
      <div className="button-row">
        <button type="button" className="button button-quiet" disabled={busy} onClick={() => openPattern(pattern)}>
          Open
        </button>
        {pattern.status === 'private' ? (
          <>
            <button
              type="button"
              className="button button-quiet"
              disabled={busy}
              onClick={() => void run(async () => {
                await requireApi().submitPattern(pattern.id);
                return 'Submitted for administrator review';
              })}
            >
              Submit
            </button>
            <button
              type="button"
              className="button button-quiet danger"
              disabled={busy}
              onClick={() => void run(async () => {
                await requireApi().deletePattern(pattern.id);
                return 'Private copy deleted';
              })}
            >
              Delete
            </button>
          </>
        ) : null}
        {pattern.status === 'pending' ? (
          <button
            type="button"
            className="button button-quiet"
            disabled={busy}
            onClick={() => void run(async () => {
              await requireApi().rescindPattern(pattern.id);
              return 'Submission rescinded';
            })}
          >
            Rescind
          </button>
        ) : null}
      </div>
    </article>
  );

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
          <span>Sign in to save private work, use canonical patterns, and follow review decisions.</span>
        </div>
      ) : (
        <>
          <div className="signed-in-note">Signed in{props.auth.subject ? ` as ${props.auth.subject.slice(0, 10)}...` : ''}</div>
          <button type="button" className="button button-primary library-save" disabled={busy} onClick={saveCurrentCopy}>
            {personalOpen ? 'Update private copy' : 'Save private copy'}
          </button>
          {(props.serverPattern || props.serverPatternId !== null) ? (
            <button type="button" className="button button-quiet library-save-new" disabled={busy} onClick={saveAsNewCopy}>
              Save as new copy
            </button>
          ) : null}

          {canonicalOpen && props.serverPattern ? (
            <div className="canonical-workflow">
              <h3>Canonical pattern</h3>
              <p>
                The shared construction stays unchanged here. Fitting changes are saved as your overlay;
                construction edits stay local until you send them as a proposal.
              </p>
              {props.serverDelta?.stale ? (
                <div className="warning-text" role="status">
                  The canonical pattern changed after these alterations were saved. Rebase keeps the same offsets
                  on the updated base; discard removes the overlay.
                </div>
              ) : null}
              <div className="delta-state-row">
                <span>{deltaCount} altered point{deltaCount === 1 ? '' : 's'}</span>
                <span>{props.serverDelta ? (props.serverDelta.stale ? 'saved overlay is stale' : 'overlay saved') : 'no saved overlay'}</span>
              </div>
              <div className="button-row">
                {props.serverDelta?.stale ? (
                  <>
                    <button type="button" className="button button-primary" disabled={busy} onClick={() => saveDelta(true)}>Rebase alterations</button>
                    <button type="button" className="button button-quiet danger" disabled={busy} onClick={discardDelta}>Discard alterations</button>
                  </>
                ) : (
                  <>
                    <button
                      type="button"
                      className="button button-quiet"
                      disabled={busy || (deltaCount === 0 && !props.serverDelta)}
                      onClick={() => saveDelta(false)}
                    >
                      Save alteration overlay
                    </button>
                    <button
                      type="button"
                      className="button button-quiet danger"
                      disabled={busy || (!props.serverDelta && deltaCount === 0)}
                      onClick={discardDelta}
                    >
                      Discard alterations
                    </button>
                  </>
                )}
                <button type="button" className="button button-quiet" disabled={busy} onClick={proposeEdit}>
                  Propose construction edit
                </button>
              </div>
            </div>
          ) : null}

          <div className="library-list" aria-live="polite">
            {busy && patterns.length === 0 ? <div className="panel-note">Loading patterns...</div> : null}
            {!busy && patterns.length === 0 ? <div className="panel-note">No library patterns are available yet.</div> : null}
            {canonicalPatterns.length > 0 ? (
              <div className="library-group">
                <h3>Canonical library</h3>
                {canonicalPatterns.map(renderPattern)}
              </div>
            ) : null}
            {personalPatterns.length > 0 ? (
              <div className="library-group">
                <h3>Private copies</h3>
                {personalPatterns.map(renderPattern)}
              </div>
            ) : null}
          </div>

          {props.auth.isAdmin ? (
            <div className="admin-queues">
              <h3>Administrator review</h3>
              <div className="library-group">
                <h4>Submissions</h4>
                {submissions.length === 0 ? <div className="panel-note">No submissions are waiting.</div> : null}
                {submissions.map((pattern) => (
                  <article key={`submission-${pattern.id}`} className="library-item review-item">
                    <div>
                      <strong>{pattern.name}</strong>
                      <span className="status-badge status-pending">pending</span>
                    </div>
                    <div className="button-row">
                      <button
                        type="button"
                        className="button button-primary"
                        disabled={busy}
                        onClick={() => void run(async () => {
                          await requireApi().approveSubmission(pattern.id);
                          return 'Submission approved into the canonical library';
                        })}
                      >
                        Approve
                      </button>
                    </div>
                    {rejectInput('submission', pattern.id, pattern.name, async (reason) => {
                      await requireApi().rejectSubmission(pattern.id, reason);
                    })}
                  </article>
                ))}
              </div>
              <div className="library-group">
                <h4>Edit proposals</h4>
                {proposals.length === 0 ? <div className="panel-note">No edit proposals are waiting.</div> : null}
                {proposals.map((proposal) => (
                  <article key={`proposal-${proposal.id}`} className="library-item review-item">
                    <div>
                      <strong>{proposal.definition.meta.name}</strong>
                      <span className="status-badge status-pending">proposal</span>
                    </div>
                    <div className="panel-note">Canonical pattern #{proposal.patternId}</div>
                    <div className="button-row">
                      <button
                        type="button"
                        className="button button-primary"
                        disabled={busy}
                        onClick={() => void run(async () => {
                          await requireApi().approveProposal(proposal.id);
                          return 'Edit proposal applied verbatim';
                        })}
                      >
                        Approve
                      </button>
                    </div>
                    {rejectInput('proposal', proposal.id, proposal.definition.meta.name, async (reason) => {
                      await requireApi().rejectProposal(proposal.id, reason);
                    })}
                  </article>
                ))}
              </div>
            </div>
          ) : null}
        </>
      )}
      {notice ? <div className="panel-note" role="status">{notice}</div> : null}
      {(error ?? props.auth.error) ? <div className="error-text" role="alert">{error ?? props.auth.error}</div> : null}
    </section>
  );
}
