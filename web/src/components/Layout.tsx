import { ArrowRightLeft, ArrowUp, Gamepad2, LogOut, Moon, Server, ShieldCheck, Sun } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import { api } from '../api/client';
import type { PanelLinkStatus, User } from '../api/types';
import { useTheme } from '../lib/theme';

interface LayoutProps {
  user: User;
  linkStatus?: PanelLinkStatus | null;
  activeNav: 'dashboard' | 'account';
  onNavigate: (view: 'dashboard' | 'account') => void;
  onLogout: () => void;
  children: ReactNode;
}

export function Layout({ user, linkStatus, activeNav, onNavigate, onLogout, children }: LayoutProps) {
  const { theme, toggle } = useTheme();
  const [switching, setSwitching] = useState(false);
  const [showScrollTop, setShowScrollTop] = useState(false);

  useEffect(() => {
    function onScroll() {
      setShowScrollTop(window.scrollY > 280);
    }
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  async function switchToPeer() {
    if (!linkStatus?.linked) return;
    setSwitching(true);
    try {
      const ticket = await api.createSsoTicket();
      if (ticket.redirect_url) {
        window.location.assign(ticket.redirect_url);
        return;
      }
      if (linkStatus.peer_url) {
        window.location.assign(`${linkStatus.peer_url}/?sso=${encodeURIComponent(ticket.token)}`);
        return;
      }
    } catch {
      if (linkStatus.peer_url) {
        window.location.assign(linkStatus.peer_url);
      }
    } finally {
      setSwitching(false);
    }
  }

  return (
    <div className="min-h-screen flex flex-col lg:flex-row">
      <aside
        className="w-full lg:w-64 shrink-0 border-b lg:border-b-0 lg:border-r flex flex-col justify-between"
        style={{ backgroundColor: 'var(--surface)', borderColor: 'var(--border)' }}
      >
        <div>
          <div
            className="flex items-center gap-3 px-5 py-4 border-b"
            style={{ borderColor: 'var(--border)' }}
          >
            <div
              className="h-9 w-9 rounded-lg flex items-center justify-center shrink-0"
              style={{ backgroundColor: 'var(--accent)', color: 'var(--accent-ink)' }}
            >
              <Gamepad2 className="h-5 w-5" />
            </div>
            <div className="min-w-0">
              <div className="font-semibold text-sm leading-tight truncate">Steam Server Manager</div>
              <div className="text-xs truncate" style={{ color: 'var(--ink-muted)' }}>
                Docker Game Fleet
              </div>
            </div>
          </div>

          <nav className="p-3 space-y-1" aria-label="Primary navigation">
            <button
              type="button"
              onClick={() => onNavigate('dashboard')}
              aria-current={activeNav === 'dashboard' ? 'page' : undefined}
              className="ssm-nav-item"
              data-active={activeNav === 'dashboard' || undefined}
            >
              <Server className="h-4 w-4" />
              Game Servers
            </button>
            <button
              type="button"
              onClick={() => onNavigate('account')}
              aria-current={activeNav === 'account' ? 'page' : undefined}
              className="ssm-nav-item"
              data-active={activeNav === 'account' || undefined}
            >
              <ShieldCheck className="h-4 w-4" />
              Account & 2FA
            </button>

            {linkStatus?.linked && (
              <div className="pt-3 mt-3 border-t" style={{ borderColor: 'var(--border)' }}>
                <button
                  type="button"
                  disabled={switching}
                  onClick={() => void switchToPeer()}
                  className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded-lg text-xs font-medium border cursor-pointer transition-colors"
                  style={{
                    backgroundColor: 'var(--surface-subtle)',
                    borderColor: 'var(--border)',
                    color: 'var(--ink)',
                  }}
                  title={`Open ${linkStatus.peer_name} with single sign-on`}
                >
                  <span className="truncate">
                    {switching ? 'Opening…' : `Open ${linkStatus.peer_name}`}
                  </span>
                  <ArrowRightLeft className="h-3.5 w-3.5 shrink-0" style={{ color: 'var(--accent)' }} />
                </button>
              </div>
            )}
          </nav>
        </div>

        <div className="p-3 border-t space-y-2" style={{ borderColor: 'var(--border)' }}>
          <div className="px-2 py-1">
            <div className="text-xs font-medium truncate">{user.email}</div>
            <div
              className="mt-0.5 flex items-center gap-1.5 text-xs"
              style={{ color: user.totp_enabled ? 'var(--ok)' : 'var(--ink-muted)' }}
            >
              {user.totp_enabled ? (
                <>
                  <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
                  <span className="font-medium">2FA Enabled</span>
                </>
              ) : (
                <span>2FA off{linkStatus?.linked ? ' · Linked' : ''}</span>
              )}
              {user.totp_enabled && linkStatus?.linked ? (
                <span style={{ color: 'var(--ink-muted)' }}>· Linked</span>
              ) : null}
            </div>
          </div>
          <div className="flex items-center gap-2">
            <button type="button" onClick={toggle} className="ssm-btn-secondary flex-1 text-xs py-1.5">
              {theme === 'dark' ? <Sun className="h-3.5 w-3.5" /> : <Moon className="h-3.5 w-3.5" />}
              {theme === 'dark' ? 'Light' : 'Dark'}
            </button>
            <button
              type="button"
              onClick={onLogout}
              className="ssm-btn-secondary text-xs py-1.5"
              title="Sign out"
              aria-label="Sign out"
            >
              <LogOut className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </aside>

      <main className="flex-1 min-w-0 p-5 lg:p-8 max-w-6xl w-full mx-auto">{children}</main>

      {showScrollTop && (
        <button
          type="button"
          onClick={() => window.scrollTo({ top: 0, behavior: 'smooth' })}
          aria-label="Go to top"
          title="Go to top"
          className="fixed bottom-5 right-5 z-40 inline-flex items-center gap-1.5 rounded-full border px-3.5 py-2 text-xs font-semibold shadow-lg transition-transform hover:-translate-y-0.5 cursor-pointer"
          style={{
            backgroundColor: 'var(--surface)',
            borderColor: 'var(--border)',
            color: 'var(--ink)',
          }}
        >
          <ArrowUp className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
          <span>Go to top</span>
        </button>
      )}
    </div>
  );
}
