import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { LibraryPanel, AuthControls, LibraryPanelProps } from './LibraryPanel';
import type { DaisyApiClient, DeltaResponse, PatternResponse, ProposalResponse } from '../api/client';
import { createBlankPattern } from '../board/editing';

function auth(overrides: Partial<AuthControls> = {}): AuthControls {
  return {
    configured: true,
    signedIn: true,
    loading: false,
    error: null,
    subject: 'subject-fixture',
    isAdmin: false,
    signIn: vi.fn(async () => {}),
    signOut: vi.fn(async () => {}),
    ...overrides,
  };
}

function patternResponse(overrides: Partial<PatternResponse> = {}): PatternResponse {
  return {
    id: 7,
    authorUserId: 1,
    ownerUserId: 1,
    status: 'private',
    name: 'Fixture copy',
    definition: createBlankPattern('Fixture copy'),
    rejectReason: null,
    submittedAt: null,
    reviewedAt: null,
    reviewedByUserId: null,
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
    ...overrides,
  };
}

function proposalResponse(overrides: Partial<ProposalResponse> = {}): ProposalResponse {
  return {
    id: 11,
    patternId: 7,
    proposerUserId: 2,
    definition: createBlankPattern('Proposal fixture'),
    status: 'pending',
    rejectReason: null,
    createdAt: '2026-01-01T00:00:00Z',
    reviewedAt: null,
    reviewedByUserId: null,
    ...overrides,
  };
}

function deltaResponse(overrides: Partial<DeltaResponse> = {}): DeltaResponse {
  return {
    id: 5,
    patternId: 7,
    pointDeltas: { 'CB Waist': { x: 2, y: -1 } },
    baseUpdatedAt: '2026-01-01T00:00:00Z',
    stale: false,
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
    ...overrides,
  };
}

function api(overrides: Partial<DaisyApiClient> = {}): DaisyApiClient {
  return {
    me: vi.fn(async () => ({ id: 1, issuer: 'issuer', subject: 'subject', isAdmin: false })),
    listPatterns: vi.fn(async () => [patternResponse()]),
    getPattern: vi.fn(async () => patternResponse()),
    createPattern: vi.fn(async () => patternResponse({ id: 8 })),
    updatePattern: vi.fn(async () => patternResponse({ id: 7 })),
    deletePattern: vi.fn(async () => {}),
    submitPattern: vi.fn(async () => patternResponse({ status: 'pending' })),
    rescindPattern: vi.fn(async () => patternResponse({ status: 'private' })),
    createProposal: vi.fn(async () => proposalResponse()),
    listSubmissionQueue: vi.fn(async () => [patternResponse({ status: 'pending', name: 'Queued submission' })]),
    approveSubmission: vi.fn(async () => patternResponse({ status: 'approved' })),
    rejectSubmission: vi.fn(async () => patternResponse({ status: 'private', rejectReason: 'reason' })),
    listProposalQueue: vi.fn(async () => [proposalResponse()]),
    approveProposal: vi.fn(async () => proposalResponse({ status: 'approved' })),
    rejectProposal: vi.fn(async () => proposalResponse({ status: 'rejected', rejectReason: 'reason' })),
    getPatternDelta: vi.fn(async () => null),
    putPatternDelta: vi.fn(async (_id, pointDeltas) => deltaResponse({ pointDeltas })),
    deletePatternDelta: vi.fn(async () => {}),
    ...overrides,
  };
}

function panelProps(overrides: Partial<LibraryPanelProps> = {}): LibraryPanelProps {
  return {
    auth: auth(),
    api: api(),
    currentDefinition: createBlankPattern(),
    currentPointDeltas: {},
    serverPatternId: null,
    serverPattern: null,
    serverDelta: null,
    onOpenServerPattern: vi.fn(),
    onServerPatternSaved: vi.fn(),
    onDeltaStateChange: vi.fn(),
    onDiscardDeltas: vi.fn(),
    ...overrides,
  };
}

describe('LibraryPanel', () => {
  it('explains offline drafting when OIDC is not configured', () => {
    render(<LibraryPanel {...panelProps({ auth: auth({ configured: false, signedIn: false }), api: null })} />);
    expect(screen.getByText(/offline drafting/i)).toBeInTheDocument();
  });

  it('signs in from the signed-out state and shows sign-in failures', async () => {
    const controls = auth({ signedIn: false });
    const { unmount } = render(<LibraryPanel {...panelProps({ auth: controls })} />);
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    expect(controls.signIn).toHaveBeenCalled();
    unmount();

    const failing = auth({ signedIn: false, signIn: vi.fn(async () => { throw new Error('provider unavailable'); }) });
    render(<LibraryPanel {...panelProps({ auth: failing })} />);
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    expect(await screen.findByText('provider unavailable')).toBeInTheDocument();
  });

  it('shows a visible loading state while restoring sign-in', () => {
    render(<LibraryPanel {...panelProps({ auth: auth({ signedIn: false, loading: true }) })} />);
    expect(screen.getByText(/checking sign-in/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeDisabled();
  });

  it('lists, opens, saves, updates, submits, rescinds, and deletes private patterns', async () => {
    const client = api();
    const onOpen = vi.fn();
    const onSaved = vi.fn();
    const { rerender } = render(<LibraryPanel {...panelProps({ api: client, onOpenServerPattern: onOpen, onServerPatternSaved: onSaved })} />);
    expect(await screen.findByText('Fixture copy')).toBeInTheDocument();
    expect(screen.getByText('Private copies')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Save private copy' }));
    await waitFor(() => expect(client.createPattern).toHaveBeenCalled());
    expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({ id: 8 }));
    fireEvent.click(screen.getByRole('button', { name: 'Open' }));
    await waitFor(() => expect(onOpen).toHaveBeenCalledWith(expect.objectContaining({ id: 7 }), {}, null));
    fireEvent.click(screen.getByRole('button', { name: 'Submit' }));
    await waitFor(() => expect(client.submitPattern).toHaveBeenCalledWith(7));
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(client.deletePattern).toHaveBeenCalledWith(7));

    rerender(<LibraryPanel {...panelProps({ api: client, serverPatternId: 7, onOpenServerPattern: onOpen, onServerPatternSaved: onSaved })} />);
    fireEvent.click(screen.getByRole('button', { name: 'Update private copy' }));
    await waitFor(() => expect(client.updatePattern).toHaveBeenCalledWith(7, expect.anything()));
    fireEvent.click(screen.getByRole('button', { name: 'Save as new copy' }));
    await waitFor(() => expect(client.createPattern).toHaveBeenCalledTimes(2));
  });

  it('shows rescind for pending personal submissions and preserves rejection feedback', async () => {
    const client = api({
      listPatterns: vi.fn(async () => [patternResponse({ status: 'pending', rejectReason: 'Needs a cleaner sleeve cap' })]),
    });
    render(<LibraryPanel {...panelProps({ api: client })} />);
    expect(await screen.findByText(/Needs a cleaner sleeve cap/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Rescind' }));
    await waitFor(() => expect(client.rescindPattern).toHaveBeenCalledWith(7));
  });

  it('groups canonical rows separately and loads overlays after the canonical row', async () => {
    const canonical = patternResponse({ id: 21, ownerUserId: null, status: 'approved', name: 'Canonical fixture' });
    const delta = deltaResponse({ patternId: 21 });
    const client = api({
      listPatterns: vi.fn(async () => [canonical, patternResponse()]),
      getPattern: vi.fn(async () => canonical),
      getPatternDelta: vi.fn(async () => delta),
    });
    const onOpen = vi.fn();
    render(<LibraryPanel {...panelProps({ api: client, onOpenServerPattern: onOpen })} />);
    expect(await screen.findByText('Canonical library')).toBeInTheDocument();
    expect(screen.getByText('Private copies')).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole('button', { name: 'Open' })[0]);
    await waitFor(() => expect(client.getPattern).toHaveBeenCalledWith(21));
    expect(client.getPatternDelta).toHaveBeenCalledWith(21);
    expect(onOpen).toHaveBeenCalledWith(canonical, delta.pointDeltas, delta);
  });

  it('saves, rebases, discards, and proposes edits for an open canonical pattern', async () => {
    const canonical = patternResponse({ id: 21, ownerUserId: null, status: 'approved', name: 'Canonical fixture' });
    const staleDelta = deltaResponse({ patternId: 21, stale: true });
    const client = api();
    const onDeltaStateChange = vi.fn();
    const onDiscard = vi.fn();
    const currentPointDeltas = { 'CB Waist': { x: 2, y: -1 } };
    render(<LibraryPanel {...panelProps({
      api: client,
      currentPointDeltas,
      serverPatternId: 21,
      serverPattern: canonical,
      serverDelta: staleDelta,
      onDeltaStateChange,
      onDiscardDeltas: onDiscard,
    })} />);
    expect(screen.getByText('Canonical pattern')).toBeInTheDocument();
    expect(screen.getByText(/canonical pattern changed/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save private copy' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Update private copy' })).not.toBeInTheDocument();
    const rebase = screen.getByRole('button', { name: 'Rebase alterations' });
    await waitFor(() => expect(rebase).not.toBeDisabled());
    fireEvent.click(rebase);
    await waitFor(() => expect(client.putPatternDelta).toHaveBeenCalledWith(21, currentPointDeltas));
    expect(onDeltaStateChange).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Discard alterations' }));
    await waitFor(() => expect(client.deletePatternDelta).toHaveBeenCalledWith(21));
    expect(onDiscard).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Propose construction edit' }));
    await waitFor(() => expect(client.createProposal).toHaveBeenCalledWith(21, expect.anything()));
  });


  it('saves a current canonical overlay without offering direct canonical mutation', async () => {
    const canonical = patternResponse({ id: 21, ownerUserId: null, status: 'approved', name: 'Canonical fixture' });
    const client = api();
    const currentPointDeltas = { 'CB Waist': { x: 2, y: -1 } };
    render(<LibraryPanel {...panelProps({
      api: client,
      currentPointDeltas,
      serverPatternId: 21,
      serverPattern: canonical,
    })} />);
    expect(screen.getByRole('button', { name: 'Save private copy' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Update private copy' })).not.toBeInTheDocument();
    const save = screen.getByRole('button', { name: 'Save alteration overlay' });
    await waitFor(() => expect(save).not.toBeDisabled());
    fireEvent.click(save);
    await waitFor(() => expect(client.putPatternDelta).toHaveBeenCalledWith(21, currentPointDeltas));
  });

  it('shows admin queues only to admins and sends required reject reasons', async () => {
    const client = api();
    const { unmount } = render(<LibraryPanel {...panelProps({ api: client })} />);
    await screen.findByText('Fixture copy');
    expect(screen.queryByText('Administrator review')).not.toBeInTheDocument();
    unmount();

    render(<LibraryPanel {...panelProps({ api: client, auth: auth({ isAdmin: true }) })} />);
    expect(await screen.findByText('Administrator review')).toBeInTheDocument();
    expect(screen.getByText('Queued submission')).toBeInTheDocument();
    expect(screen.getByText('Proposal fixture')).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole('button', { name: 'Approve' })[0]);
    await waitFor(() => expect(client.approveSubmission).toHaveBeenCalledWith(7));
    fireEvent.click(screen.getAllByRole('button', { name: 'Approve' })[1]);
    await waitFor(() => expect(client.approveProposal).toHaveBeenCalledWith(11));

    expect(screen.getAllByRole('button', { name: 'Reject' })[0]).toBeDisabled();
    const input = screen.getByLabelText('Reject reason for Queued submission');
    fireEvent.change(input, { target: { value: 'Does not meet library scope' } });
    const rejectButtons = screen.getAllByRole('button', { name: 'Reject' });
    fireEvent.click(rejectButtons[0]);
    await waitFor(() => expect(client.rejectSubmission).toHaveBeenCalledWith(7, 'Does not meet library scope'));

    const proposalInput = screen.getByLabelText('Reject reason for Proposal fixture');
    fireEvent.change(proposalInput, { target: { value: 'Changes the wrong construction' } });
    fireEvent.click(screen.getAllByRole('button', { name: 'Reject' })[1]);
    await waitFor(() => expect(client.rejectProposal).toHaveBeenCalledWith(11, 'Changes the wrong construction'));
  });

  it('disables mutation controls while library work is busy', async () => {
    const pendingList: { resolve?: (rows: PatternResponse[]) => void } = {};
    const client = api({
      listPatterns: vi.fn(() => new Promise<PatternResponse[]>((resolve) => {
        pendingList.resolve = resolve;
      })),
    });
    render(<LibraryPanel {...panelProps({ api: client })} />);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save private copy' })).toBeDisabled());
    pendingList.resolve?.([patternResponse()]);
    expect(await screen.findByText('Fixture copy')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save private copy' })).not.toBeDisabled());
  });

  it('shows backend failures without crashing the drafting surface', async () => {
    const client = api({ listPatterns: vi.fn(async () => { throw new Error('backend unavailable'); }) });
    render(<LibraryPanel {...panelProps({ api: client })} />);
    expect(await screen.findByText('backend unavailable')).toBeInTheDocument();
  });
});
