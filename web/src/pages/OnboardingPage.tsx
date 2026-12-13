import { Gamepad2 } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type { User } from '../api/types';

export function OnboardingPage({ onComplete }: { onComplete: (user: User) => void }) {
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (password.length < 8) {
      setError('Password must be at least 8 characters.');
      return;
    }
    if (password !== confirm) {
      setError('Passwords do not match.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const user = await api.onboarding(email, password);
      onComplete(user);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Onboarding failed');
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
          <h1 className="text-2xl font-bold tracking-tight">Create Admin Account</h1>
          <p className="text-sm" style={{ color: 'var(--ink-muted)' }}>
            Set up your Steam Server Manager administrator login. You can enable 2FA right after signing in.
          </p>
        </div>

        <form onSubmit={submit} className="space-y-4">
          <div className="space-y-1.5">
            <label htmlFor="onb-email" className="text-sm font-medium block">
              Email
            </label>
            <input
              id="onb-email"
              className="ssm-input"
              type="email"
              required
              autoComplete="email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
            />
          </div>
          <div className="space-y-1.5">
            <label htmlFor="onb-pass" className="text-sm font-medium block">
              Password (min 8 characters)
            </label>
            <input
              id="onb-pass"
              className="ssm-input"
              type="password"
              required
              minLength={8}
              autoComplete="new-password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
          </div>
          <div className="space-y-1.5">
            <label htmlFor="onb-confirm" className="text-sm font-medium block">
              Confirm Password
            </label>
            <input
              id="onb-confirm"
              className="ssm-input"
              type="password"
              required
              minLength={8}
              autoComplete="new-password"
              value={confirm}
              onChange={(e) => setConfirm(e.target.value)}
            />
          </div>
          {error && (
            <p role="alert" className="ssm-alert">
              {error}
            </p>
          )}
          <button type="submit" className="ssm-btn-primary w-full py-2.5" disabled={busy}>
            {busy ? 'Creating account...' : 'Create account'}
          </button>
        </form>
      </div>
    </div>
  );
}
