import { ArrowRight, Gamepad2, KeyRound, Link2, ShieldCheck } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type { PanelLinkStatus, User } from '../api/types';

type LoginMethod = 'password' | 'totp';

export function LoginPage({
  linkStatus,
  initialError,
  onAuthenticated,
}: {
  linkStatus?: PanelLinkStatus | null;
  initialError?: string | null;
  onAuthenticated: (user: User) => void;
}) {
  const [step, setStep] = useState<'email' | 'method'>('email');
  const [email, setEmail] = useState('');
  const [canPasswordlessTotp, setCanPasswordlessTotp] = useState(false);
  const [selectedMethod, setSelectedMethod] = useState<LoginMethod | null>(null);
  const [password, setPassword] = useState('');
  const [totpRequired, setTotpRequired] = useState(false);
  const [totpCode, setTotpCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(initialError ?? null);

  async function continueWithEmail(e: FormEvent) {
    e.preventDefault();
    const trimmed = email.trim();
    if (!trimmed) return;
    setBusy(true);
    setError(null);
    try {
      const methods = await api
        .loginMethods(trimmed)
        .catch(() => ({ password: true, passwordless_totp: false }));
      setCanPasswordlessTotp(Boolean(methods.passwordless_totp));
      setSelectedMethod(methods.passwordless_totp ? null : 'password');
      setTotpRequired(false);
      setTotpCode('');
      setPassword('');
      setStep('method');
    } finally {
      setBusy(false);
    }
  }

  async function submitCredentials(e: FormEvent) {
    e.preventDefault();
    if (!selectedMethod) return;
    setBusy(true);
    setError(null);
    try {
      const isTotpOnly = selectedMethod === 'totp';
      const user = await api.login(
        email.trim(),
        isTotpOnly ? '' : password,
        isTotpOnly || totpRequired ? totpCode.trim() : undefined,
      );
      onAuthenticated(user);
    } catch (err) {
      if (err instanceof ApiError && err.code === 'totp_required') {
        setTotpRequired(true);
        setError('Enter the 6-digit code from your authenticator app.');
        return;
      }
      setError(err instanceof ApiError ? err.detail : 'Failed to sign in');
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="min-h-screen flex items-center justify-center p-4">
      <div className="ssm-card w-full max-w-md p-8 space-y-6 shadow-sm">
        <div className="space-y-2">
          <div
            className="h-11 w-11 rounded-xl flex items-center justify-center"
            style={{ backgroundColor: 'var(--accent)', color: 'var(--accent-ink)' }}
          >
            <Gamepad2 className="h-6 w-6" />
          </div>
          <h1 className="text-2xl font-bold tracking-tight">Sign in</h1>
          <p className="text-sm" style={{ color: 'var(--ink-muted)' }}>
            Manage your Steam & Docker dedicated game servers.
          </p>
        </div>

        {step === 'email' ? (
          <form onSubmit={continueWithEmail} className="space-y-4">
            <div className="space-y-1.5">
              <label htmlFor="login-email" className="text-sm font-medium block">
                Email
              </label>
              <input
                id="login-email"
                className="ssm-input"
                type="email"
                required
                autoFocus
                autoComplete="email"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                disabled={busy}
              />
            </div>

            {error && (
              <p role="alert" className="ssm-alert">
                {error}
              </p>
            )}

            <button type="submit" className="ssm-btn-primary w-full py-2.5" disabled={busy}>
              <span>{busy ? 'Checking...' : 'Continue'}</span>
              {!busy && <ArrowRight className="h-4 w-4" />}
            </button>
          </form>
        ) : (
          <form onSubmit={submitCredentials} className="space-y-4">
            <div
              className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
              style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
            >
              <span className="truncate font-medium">{email.trim()}</span>
              <button
                type="button"
                className="font-semibold underline shrink-0 cursor-pointer"
                style={{ color: 'var(--accent)' }}
                disabled={busy}
                onClick={() => {
                  setStep('email');
                  setSelectedMethod(null);
                  setPassword('');
                  setTotpCode('');
                  setTotpRequired(false);
                  setError(null);
                }}
              >
                Change
              </button>
            </div>

            {canPasswordlessTotp && (
              <div className="space-y-2">
                <div className="text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
                  Choose sign-in method
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      setSelectedMethod('totp');
                      setTotpRequired(false);
                      setError(null);
                    }}
                    className="flex items-center gap-2 rounded-lg border px-3 py-2.5 text-left text-xs font-medium transition-colors cursor-pointer"
                    style={{
                      backgroundColor:
                        selectedMethod === 'totp' ? 'var(--accent-soft)' : 'var(--surface)',
                      borderColor:
                        selectedMethod === 'totp' ? 'var(--accent)' : 'var(--border)',
                      color: selectedMethod === 'totp' ? 'var(--accent)' : 'var(--ink)',
                    }}
                  >
                    <ShieldCheck className="h-4 w-4 shrink-0" />
                    <div className="min-w-0">
                      <div>2FA Code</div>
                      <div className="text-[11px] font-normal truncate" style={{ color: 'var(--ink-muted)' }}>
                        Passwordless
                      </div>
                    </div>
                  </button>

                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      setSelectedMethod('password');
                      setTotpRequired(false);
                      setTotpCode('');
                      setError(null);
                    }}
                    className="flex items-center gap-2 rounded-lg border px-3 py-2.5 text-left text-xs font-medium transition-colors cursor-pointer"
                    style={{
                      backgroundColor:
                        selectedMethod === 'password' ? 'var(--accent-soft)' : 'var(--surface)',
                      borderColor:
                        selectedMethod === 'password' ? 'var(--accent)' : 'var(--border)',
                      color: selectedMethod === 'password' ? 'var(--accent)' : 'var(--ink)',
                    }}
                  >
                    <KeyRound className="h-4 w-4 shrink-0" />
                    <div className="min-w-0">
                      <div>Password</div>
                      <div className="text-[11px] font-normal truncate" style={{ color: 'var(--ink-muted)' }}>
                        Standard login
                      </div>
                    </div>
                  </button>
                </div>
              </div>
            )}

            {selectedMethod === 'password' && (
              <div className="space-y-1.5">
                <label htmlFor="login-pass" className="text-sm font-medium block">
                  Password
                </label>
                <input
                  id="login-pass"
                  className="ssm-input"
                  type="password"
                  required
                  autoFocus
                  autoComplete="current-password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  disabled={busy}
                />
              </div>
            )}

            {(selectedMethod === 'totp' || (selectedMethod === 'password' && totpRequired)) && (
              <div className="space-y-1.5">
                <label htmlFor="login-totp" className="text-sm font-medium block">
                  Authenticator code
                </label>
                <input
                  id="login-totp"
                  className="ssm-input font-mono"
                  type="text"
                  inputMode="numeric"
                  autoComplete="one-time-code"
                  autoFocus
                  placeholder="123456"
                  required
                  value={totpCode}
                  onChange={(e) => setTotpCode(e.target.value)}
                  disabled={busy}
                />
              </div>
            )}

            {error && (
              <p role="alert" className="ssm-alert">
                {error}
              </p>
            )}

            {selectedMethod && (
              <button type="submit" className="ssm-btn-primary w-full py-2.5" disabled={busy}>
                {busy ? 'Signing in...' : 'Sign in'}
              </button>
            )}
          </form>
        )}

        {linkStatus?.linked && (
          <div
            className="rounded-lg border p-3 text-xs flex items-start gap-2.5"
            style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
          >
            <Link2 className="h-4 w-4 shrink-0 mt-0.5" style={{ color: 'var(--accent)' }} />
            <div style={{ color: 'var(--ink-muted)' }}>
              Linked with <strong style={{ color: 'var(--ink)' }}>{linkStatus.peer_name}</strong>. Use your shared account &amp; 2FA, or sign in via the switcher inside{' '}
              {linkStatus.peer_url ? (
                <a
                  href={linkStatus.peer_url}
                  className="underline font-medium"
                  style={{ color: 'var(--accent)' }}
                >
                  {linkStatus.peer_name}
                </a>
              ) : (
                linkStatus.peer_name
              )}
              .
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
