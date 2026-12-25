import { User, UserManager, UserManagerSettings } from 'oidc-client-ts';

export interface OidcRuntimeConfig {
  authority: string;
  clientId: string;
  redirectUri: string;
  silentRedirectUri: string;
  postLogoutRedirectUri: string;
  scope: string;
  audience?: string;
}

export interface AuthSnapshot {
  configured: boolean;
  signedIn: boolean;
  loading: boolean;
  error: string | null;
  subject: string | null;
}

function isLoopbackHostname(hostname: string): boolean {
  return hostname === 'localhost' || hostname === '127.0.0.1' || hostname === '::1' || hostname === '[::1]';
}

export function validateOidcUrl(value: string, label: string): string | null {
  try {
    const url = new URL(value);
    if (url.username || url.password) return `${label} must not contain credentials`;
    if (url.protocol !== 'https:' && !(url.protocol === 'http:' && isLoopbackHostname(url.hostname))) {
      return `${label} must use HTTPS outside loopback development`;
    }
    return null;
  } catch {
    return `${label} is not a valid absolute URL`;
  }
}

export function loadOidcConfig(env: Record<string, string | undefined> = import.meta.env): OidcRuntimeConfig | null {
  const authority = env.VITE_OIDC_ISSUER?.trim();
  const clientId = env.VITE_OIDC_CLIENT_ID?.trim();
  if (!authority || !clientId) return null;
  const origin = window.location.origin;
  return {
    authority,
    clientId,
    redirectUri: env.VITE_OIDC_REDIRECT_URI?.trim() || `${origin}/auth/callback`,
    silentRedirectUri: env.VITE_OIDC_SILENT_REDIRECT_URI?.trim() || `${origin}/auth/silent`,
    postLogoutRedirectUri: env.VITE_OIDC_POST_LOGOUT_REDIRECT_URI?.trim() || origin,
    scope: env.VITE_OIDC_SCOPE?.trim() || 'openid profile',
    audience: env.VITE_OIDC_AUDIENCE?.trim() || undefined,
  };
}

export function oidcConfigProblems(config: OidcRuntimeConfig): string[] {
  return [
    validateOidcUrl(config.authority, 'OIDC issuer'),
    validateOidcUrl(config.redirectUri, 'OIDC redirect URI'),
    validateOidcUrl(config.silentRedirectUri, 'OIDC silent redirect URI'),
    validateOidcUrl(config.postLogoutRedirectUri, 'OIDC post-sign-out redirect URI'),
  ].filter((problem): problem is string => problem !== null);
}

export function isSignInCallbackUrl(url: URL = new URL(window.location.href)): boolean {
  return url.searchParams.has('code') && url.searchParams.has('state');
}

export class DaisyAuth {
  private readonly manager: UserManager;
  private renewError: string | null = null;
  private signInCompletion: Promise<User | null> | null = null;

  constructor(config: OidcRuntimeConfig) {
    const settings: UserManagerSettings = {
      authority: config.authority,
      client_id: config.clientId,
      redirect_uri: config.redirectUri,
      silent_redirect_uri: config.silentRedirectUri,
      post_logout_redirect_uri: config.postLogoutRedirectUri,
      response_type: 'code',
      scope: config.scope,
      automaticSilentRenew: true,
      includeIdTokenInSilentRenew: false,
      extraQueryParams: config.audience ? { audience: config.audience } : undefined,
    };
    this.manager = new UserManager(settings);
    this.manager.events.addSilentRenewError((error) => {
      this.renewError = error instanceof Error ? error.message : String(error);
    });
  }

  async signIn(): Promise<void> {
    this.signInCompletion = null;
    await this.manager.signinRedirect();
  }

  async completeSignIn(): Promise<User | null> {
    if (!isSignInCallbackUrl()) {
      this.signInCompletion = null;
      return null;
    }
    if (!this.signInCompletion) {
      this.signInCompletion = (async () => {
        const user = await this.manager.signinRedirectCallback();
        const url = new URL(window.location.href);
        window.history.replaceState({}, document.title, url.origin === window.location.origin ? '/' : url.pathname);
        return user;
      })();
    }
    return this.signInCompletion;
  }

  async signOut(): Promise<void> {
    this.signInCompletion = null;
    try {
      await this.manager.signoutRedirect();
    } catch {
      // Some providers do not support RP-initiated logout. Local sign-out is
      // still safe because API access is bearer-token based rather than ambient.
      await this.manager.removeUser();
    }
  }

  async currentUser(): Promise<User | null> {
    const user = await this.manager.getUser();
    return user && !user.expired ? user : null;
  }

  async accessToken(): Promise<string | null> {
    const user = await this.manager.getUser();
    if (!user) return null;
    if (!user.expired) return user.access_token ?? null;
    try {
      const renewed = await this.manager.signinSilent();
      return renewed && !renewed.expired ? renewed.access_token ?? null : null;
    } catch {
      return null;
    }
  }

  silentRenewError(): string | null {
    return this.renewError;
  }
}
