import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { LibraryPanel, AuthControls } from './LibraryPanel';
import type { DaisyApiClient, PatternResponse } from '../api/client';
import { createBlankPattern } from '../board/editing';

function auth(overrides: Partial<AuthControls> = {}): AuthControls {
  return {
    configured: true,
    signedIn: true,
    loading: false,
    error: null,
    subject: 'subject-fixture',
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

function api(overrides: Partial<DaisyApiClient> = {}): DaisyApiClient {
  return {
    me: vi.fn(async () => ({ id: 1, issuer: 'issuer', subject: 'subject', isAdmin: false })),
    listPatterns: vi.fn(async () => [patternResponse()]),
    getPattern: vi.fn(async () => patternResponse()),
    createPattern: vi.fn(async () => patternResponse({ id: 8 })),
    updatePattern: vi.fn(async () => patternResponse({ id: 7 })),
    deletePattern: vi.fn(async () => {}),
    ...overrides,
  };
}

describe('LibraryPanel', () => {
  it('explains offline drafting when OIDC is not configured', () => {
    render(<LibraryPanel auth={auth({ configured: false, signedIn: false })} api={null} currentDefinition={createBlankPattern()} serverPatternId={null} onOpenServerPattern={vi.fn()} onServerPatternSaved={vi.fn()} />);
    expect(screen.getByText(/offline drafting/i)).toBeInTheDocument();
  });

  it('signs in from the signed-out state and shows sign-in failures', async () => {
    const controls = auth({ signedIn: false });
    render(<LibraryPanel auth={controls} api={api()} currentDefinition={createBlankPattern()} serverPatternId={null} onOpenServerPattern={vi.fn()} onServerPatternSaved={vi.fn()} />);
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    expect(controls.signIn).toHaveBeenCalled();

    const failing = auth({ signedIn: false, signIn: vi.fn(async () => { throw new Error('provider unavailable'); }) });
    render(<LibraryPanel auth={failing} api={api()} currentDefinition={createBlankPattern()} serverPatternId={null} onOpenServerPattern={vi.fn()} onServerPatternSaved={vi.fn()} />);
    fireEvent.click(screen.getAllByRole('button', { name: 'Sign in' })[1]);
    expect(await screen.findByText('provider unavailable')).toBeInTheDocument();
  });

  it('shows a visible loading state while restoring sign-in', () => {
    render(<LibraryPanel auth={auth({ signedIn: false, loading: true })} api={api()} currentDefinition={createBlankPattern()} serverPatternId={null} onOpenServerPattern={vi.fn()} onServerPatternSaved={vi.fn()} />);
    expect(screen.getByText(/checking sign-in/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeDisabled();
  });

  it('lists, opens, saves, updates, and deletes private patterns', async () => {
    const client = api();
    const onOpen = vi.fn();
    const onSaved = vi.fn();
    const { rerender } = render(<LibraryPanel auth={auth()} api={client} currentDefinition={createBlankPattern()} serverPatternId={null} onOpenServerPattern={onOpen} onServerPatternSaved={onSaved} />);
    expect(await screen.findByText('Fixture copy')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Save private copy' }));
    await waitFor(() => expect(client.createPattern).toHaveBeenCalled());
    expect(onSaved).toHaveBeenCalledWith(8);
    fireEvent.click(screen.getByRole('button', { name: 'Open' }));
    expect(onOpen).toHaveBeenCalledWith(7, expect.objectContaining({ meta: expect.objectContaining({ name: 'Fixture copy' }) }));
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(client.deletePattern).toHaveBeenCalledWith(7));

    rerender(<LibraryPanel auth={auth()} api={client} currentDefinition={createBlankPattern()} serverPatternId={7} onOpenServerPattern={onOpen} onServerPatternSaved={onSaved} />);
    fireEvent.click(screen.getByRole('button', { name: 'Update private copy' }));
    await waitFor(() => expect(client.updatePattern).toHaveBeenCalledWith(7, expect.anything()));
    fireEvent.click(screen.getByRole('button', { name: 'Save as new copy' }));
    await waitFor(() => expect(client.createPattern).toHaveBeenCalledTimes(2));
  });

  it('shows backend failures without crashing the drafting surface', async () => {
    const client = api({ listPatterns: vi.fn(async () => { throw new Error('backend unavailable'); }) });
    render(<LibraryPanel auth={auth()} api={client} currentDefinition={createBlankPattern()} serverPatternId={null} onOpenServerPattern={vi.fn()} onServerPatternSaved={vi.fn()} />);
    expect(await screen.findByText('backend unavailable')).toBeInTheDocument();
  });
});
