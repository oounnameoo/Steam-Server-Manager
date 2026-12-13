import { useEffect, useState } from 'react';
import { api, ApiError } from './api/client';
import type { PanelLinkStatus, User } from './api/types';
import { Layout } from './components/Layout';
import { AccountPage } from './pages/AccountPage';
import { DashboardPage } from './pages/DashboardPage';
import { LoginPage } from './pages/LoginPage';
import { OnboardingPage } from './pages/OnboardingPage';
import { ServerDetailPage } from './pages/ServerDetailPage';

type AuthState = 'loading' | 'onboarding' | 'unauthenticated' | 'authenticated';

export function App() {
  const [authState, setAuthState] = useState<AuthState>('loading');
  const [user, setUser] = useState<User | null>(null);
  const [linkStatus, setLinkStatus] = useState<PanelLinkStatus | null>(null);
  const [ssoError, setSsoError] = useState<string | null>(null);
  const [view, setView] = useState<'dashboard' | 'account'>('dashboard');
  const [selectedServerId, setSelectedServerId] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    async function bootstrap() {
      const linkPromise = api.linkStatus().catch(() => null);
      const params = new URLSearchParams(window.location.search);
      const ssoToken = params.get('sso');
      if (ssoToken) {
        params.delete('sso');
        const qs = params.toString();
        const nextUrl = `${window.location.pathname}${qs ? `?${qs}` : ''}${window.location.hash}`;
        window.history.replaceState({}, '', nextUrl);
        try {
          const me = await api.exchangeSsoToken(ssoToken);
          const link = await linkPromise;
          if (!active) return;
          setLinkStatus(link);
          setUser(me);
          setSsoError(null);
          setAuthState('authenticated');
          return;
        } catch (err) {
          if (active) {
            setSsoError(
              err instanceof ApiError
                ? err.detail
                : 'Single sign-on token was invalid or expired. Please sign in again.',
            );
          }
        }
      }

      try {
        const [me, link] = await Promise.all([api.me(), linkPromise]);
        if (!active) return;
        setLinkStatus(link);
        setUser(me);
        setAuthState('authenticated');
      } catch {
        const link = await linkPromise;
        try {
          const status = await api.onboardingStatus();
          if (!active) return;
          setLinkStatus(link);
          setAuthState(status.onboarding_required ? 'onboarding' : 'unauthenticated');
        } catch {
          if (active) {
            setLinkStatus(link);
            setAuthState('unauthenticated');
          }
        }
      }
    }
    void bootstrap();
    return () => {
      active = false;
    };
  }, []);

  async function handleLogout() {
    try {
      await api.logout();
    } catch {
      /* ignore */
    }
    setUser(null);
    setSelectedServerId(null);
    setAuthState('unauthenticated');
  }

  if (authState === 'loading') {
    return (
      <div className="min-h-screen flex items-center justify-center text-sm" style={{ color: 'var(--ink-muted)' }}>
        Loading Steam Server Manager...
      </div>
    );
  }

  if (authState === 'onboarding') {
    return (
      <OnboardingPage
        onComplete={(u) => {
          setUser(u);
          setAuthState('authenticated');
        }}
      />
    );
  }

  if (authState === 'unauthenticated' || !user) {
    return (
      <LoginPage
        linkStatus={linkStatus}
        initialError={ssoError}
        onAuthenticated={(u) => {
          setUser(u);
          setSsoError(null);
          setAuthState('authenticated');
        }}
      />
    );
  }

  return (
    <Layout
      user={user}
      linkStatus={linkStatus}
      activeNav={view}
      onNavigate={(next) => {
        setView(next);
        if (next === 'dashboard') setSelectedServerId(null);
      }}
      onLogout={() => void handleLogout()}
    >
      {view === 'account' ? (
        <AccountPage user={user} linkStatus={linkStatus} onUpdated={(u) => setUser(u)} />
      ) : selectedServerId ? (
        <ServerDetailPage serverId={selectedServerId} onBack={() => setSelectedServerId(null)} />
      ) : (
        <DashboardPage onSelectServer={(id) => setSelectedServerId(id)} />
      )}
    </Layout>
  );
}
