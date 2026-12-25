import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DaisyAuth, isSignInCallbackUrl, oidcConfigProblems, validateOidcUrl, type OidcRuntimeConfig } from './oidc';

const managerState = vi.hoisted(() => ({
  instances: [] as Array<{
    settings: Record<string, unknown>;
    user: unknown;
    renewed: unknown;
    signinRedirect: ReturnType<typeof vi.fn>;
    signinRedirectCallback: ReturnType<typeof vi.fn>;
    signoutRedirect: ReturnType<typeof vi.fn>;
    signinSilent: ReturnType<typeof vi.fn>;
    getUser: ReturnType<typeof vi.fn>;
    removeUser: ReturnType<typeof vi.fn>;
    silentRenewErrorHandler: ((error: unknown) => void) | null;
  }>,
}));

vi.mock('oidc-client-ts', () => ({
  UserManager: class MockUserManager {
    settings: Record<string, unknown>;
    user: unknown = null;
    renewed: unknown = null;
    silentRenewErrorHandler: ((error: unknown) => void) | null = null;
    events = { addSilentRenewError: (handler: (error: unknown) => void) => { this.silentRenewErrorHandler = handler; } };
    signinRedirect = vi.fn(async () => {});
    signinRedirectCallback = vi.fn(async () => this.user);
    signoutRedirect = vi.fn(async () => {});
    signinSilent = vi.fn(async () => this.renewed);
    getUser = vi.fn(async () => this.user);
    removeUser = vi.fn(async () => { this.user = null; });
    constructor(settings: Record<string, unknown>) {
      this.settings = settings;
      managerState.instances.push(this as never);
    }
  },
}));

function config(overrides: Partial<OidcRuntimeConfig> = {}): OidcRuntimeConfig {
  return {
    authority: 'https://issuer.example',
    clientId: 'daisy-web',
    redirectUri: 'https://app.example/auth/callback',
    silentRedirectUri: 'https://app.example/auth/silent',
    postLogoutRedirectUri: 'https://app.example/',
    scope: 'openid profile',
    audience: 'daisy-api',
    ...overrides,
  };
}

describe('OIDC configuration safety', () => {
  beforeEach(() => {
    managerState.instances.length = 0;
    window.history.replaceState({}, '', 'http://localhost:3000/');
  });

  it('accepts HTTPS and loopback HTTP development URLs only', () => {
    expect(validateOidcUrl('https://issuer.example', 'issuer')).toBeNull();
    expect(validateOidcUrl('http://127.0.0.1:8080', 'issuer')).toBeNull();
    expect(validateOidcUrl('http://auth.example.com', 'issuer')).toMatch(/https/i);
    expect(validateOidcUrl('https://user:password@issuer.example', 'issuer')).toMatch(/credentials/i);
    expect(validateOidcUrl('not a url', 'issuer')).toMatch(/valid absolute/i);
  });

  it('reports every invalid redirect URL', () => {
    const problems = oidcConfigProblems({
      authority: 'https://issuer.example', clientId: 'client', redirectUri: 'bad',
      silentRedirectUri: 'https://app.example/silent', postLogoutRedirectUri: 'https://app.example', scope: 'openid',
    });
    expect(problems).toHaveLength(1);
    expect(problems[0]).toMatch(/redirect uri/i);
  });

  it('detects authorization-code callback URLs', () => {
    expect(isSignInCallbackUrl(new URL('https://app.example/auth/callback?code=abc&state=xyz'))).toBe(true);
    expect(isSignInCallbackUrl(new URL('https://app.example/'))).toBe(false);
  });
});

describe('DaisyAuth browser token behavior', () => {
  beforeEach(() => {
    managerState.instances.length = 0;
    window.history.replaceState({}, '', 'http://localhost:3000/');
  });

  it('configures Authorization Code plus PKCE browser renewal without exposing client secrets', () => {
    new DaisyAuth(config());
    const settings = managerState.instances[0].settings;
    expect(settings.response_type).toBe('code');
    expect(settings.automaticSilentRenew).toBe(true);
    expect(settings.client_secret).toBeUndefined();
    expect(settings.extraQueryParams).toEqual({ audience: 'daisy-api' });
  });

  it('returns the current unexpired access token without renewal', async () => {
    const auth = new DaisyAuth(config());
    const manager = managerState.instances[0];
    manager.user = { expired: false, access_token: 'token-current', profile: { sub: 'subject' } };
    expect(await auth.accessToken()).toBe('token-current');
    expect(manager.signinSilent).not.toHaveBeenCalled();
  });

  it('renews an expired token once and returns null when renewal fails', async () => {
    const auth = new DaisyAuth(config());
    const manager = managerState.instances[0];
    manager.user = { expired: true, access_token: 'token-expired', profile: { sub: 'subject' } };
    manager.renewed = { expired: false, access_token: 'token-renewed' };
    expect(await auth.accessToken()).toBe('token-renewed');
    expect(manager.signinSilent).toHaveBeenCalledTimes(1);

    manager.renewed = null;
    expect(await auth.accessToken()).toBeNull();
    expect(manager.signinSilent).toHaveBeenCalledTimes(2);
  });


  it('shares one callback completion across strict-mode effect invocations', async () => {
    const auth = new DaisyAuth(config());
    const manager = managerState.instances[0];
    manager.user = { expired: false, access_token: 'token-current', profile: { sub: 'subject' } };
    window.history.replaceState({}, '', 'http://localhost:3000/auth/callback?code=abc&state=xyz');
    const [first, second] = await Promise.all([auth.completeSignIn(), auth.completeSignIn()]);
    expect(first).toEqual(expect.objectContaining({ access_token: 'token-current' }));
    expect(second).toEqual(expect.objectContaining({ access_token: 'token-current' }));
    expect(manager.signinRedirectCallback).toHaveBeenCalledTimes(1);
  });

  it('falls back to local sign-out when provider logout is unsupported', async () => {
    const auth = new DaisyAuth(config());
    const manager = managerState.instances[0];
    manager.user = { expired: false, access_token: 'token-current', profile: { sub: 'subject' } };
    manager.signoutRedirect.mockRejectedValueOnce(new Error('unsupported'));
    await auth.signOut();
    expect(manager.removeUser).toHaveBeenCalled();
  });

  it('completes only authorization callback URLs and records silent renewal errors', async () => {
    const auth = new DaisyAuth(config());
    const manager = managerState.instances[0];
    expect(await auth.completeSignIn()).toBeNull();
    expect(manager.signinRedirectCallback).not.toHaveBeenCalled();

    manager.user = { expired: false, access_token: 'token-current', profile: { sub: 'subject' } };
    window.history.replaceState({}, '', 'http://localhost:3000/auth/callback?code=abc&state=xyz');
    expect(await auth.completeSignIn()).toEqual(expect.objectContaining({ access_token: 'token-current' }));
    expect(manager.signinRedirectCallback).toHaveBeenCalledTimes(1);
    expect(window.location.search).toBe('');

    manager.silentRenewErrorHandler?.(new Error('renewal failed'));
    expect(auth.silentRenewError()).toBe('renewal failed');
  });
});
