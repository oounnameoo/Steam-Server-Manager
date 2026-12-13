import { ArrowRightLeft, Check, Copy, Link2, ShieldCheck } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type { PanelLinkStatus, User } from '../api/types';

export function AccountPage({
  user,
  linkStatus,
  onUpdated,
}: {
  user: User;
  linkStatus?: PanelLinkStatus | null;
  onUpdated: (u: User) => void;
}) {
  const [switching, setSwitching] = useState(false);
  const [email, setEmail] = useState(user.email);
  const [currentPassword, setCurrentPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [profileBusy, setProfileBusy] = useState(false);
  const [profileMsg, setProfileMsg] = useState<string | null>(null);
  const [profileErr, setProfileErr] = useState<string | null>(null);

  const [totpEnabled, setTotpEnabled] = useState(user.totp_enabled);
  const [passwordlessTotp, setPasswordlessTotp] = useState(Boolean(user.passwordless_totp));
  const [enrolling, setEnrolling] = useState(false);
  const [secret, setSecret] = useState('');
  const [qrUri, setQrUri] = useState('');
  const [qrSvg, setQrSvg] = useState('');
  const [copiedSecret, setCopiedSecret] = useState(false);
  const [code, setCode] = useState('');
  const [totpBusy, setTotpBusy] = useState(false);
  const [totpMsg, setTotpMsg] = useState<string | null>(null);
  const [totpErr, setTotpErr] = useState<string | null>(null);

  useEffect(() => {
    void api.totpStatus().then((r) => {
      setTotpEnabled(r.totp_enabled);
      setPasswordlessTotp(Boolean(r.passwordless_totp));
    });
  }, []);

  async function saveProfile(e: FormEvent) {
    e.preventDefault();
    setProfileBusy(true);
    setProfileMsg(null);
    setProfileErr(null);
    try {
      const updated = await api.updateAccount({
        email: email.trim(),
        ...(newPassword ? { current_password: currentPassword, new_password: newPassword } : {}),
      });
      onUpdated(updated);
      setCurrentPassword('');
      setNewPassword('');
      setProfileMsg('Account updated.');
    } catch (err) {
      setProfileErr(err instanceof ApiError ? err.detail : 'Failed to update account');
    } finally {
      setProfileBusy(false);
    }
  }

  async function beginTotp() {
    setTotpBusy(true);
    setTotpErr(null);
    setTotpMsg(null);
    try {
      const res = await api.totpEnroll();
      setSecret(res.secret);
      setQrUri(res.qr_uri);
      setQrSvg(res.qr_svg ?? '');
      setEnrolling(true);
    } catch (err) {
      setTotpErr(err instanceof ApiError ? err.detail : 'Failed to start 2FA enrollment');
    } finally {
      setTotpBusy(false);
    }
  }

  async function confirmTotp() {
    setTotpBusy(true);
    setTotpErr(null);
    try {
      const res = await api.totpConfirm(code);
      const pwless = res.passwordless_totp ?? true;
      setTotpEnabled(true);
      setPasswordlessTotp(pwless);
      setEnrolling(false);
      setCode('');
      setSecret('');
      setQrUri('');
      setQrSvg('');
      setTotpMsg('Two-factor authentication and passwordless 2FA sign-in enabled.');
      onUpdated({ ...user, totp_enabled: true, passwordless_totp: pwless });
    } catch (err) {
      setTotpErr(err instanceof ApiError ? err.detail : 'Invalid 6-digit code');
    } finally {
      setTotpBusy(false);
    }
  }

  async function disableTotp() {
    setTotpBusy(true);
    setTotpErr(null);
    try {
      await api.totpDisable(code);
      setTotpEnabled(false);
      setPasswordlessTotp(false);
      setCode('');
      setTotpMsg('Two-factor authentication disabled.');
      onUpdated({ ...user, totp_enabled: false, passwordless_totp: false });
    } catch (err) {
      setTotpErr(err instanceof ApiError ? err.detail : 'Invalid 6-digit code');
    } finally {
      setTotpBusy(false);
    }
  }

  async function togglePasswordless(nextEnabled: boolean) {
    setTotpBusy(true);
    setTotpErr(null);
    setTotpMsg(null);
    try {
      const res = await api.totpSetPasswordless(nextEnabled);
      setPasswordlessTotp(res.passwordless_totp);
      setTotpMsg(
        res.passwordless_totp
          ? 'Passwordless 2FA sign-in enabled.'
          : 'Passwordless 2FA sign-in turned off (password required on sign-in).',
      );
      onUpdated({ ...user, passwordless_totp: res.passwordless_totp });
    } catch (err) {
      setTotpErr(err instanceof ApiError ? err.detail : 'Failed to update passwordless 2FA setting');
    } finally {
      setTotpBusy(false);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold tracking-tight">Account & 2FA</h1>
        <p className="text-sm mt-0.5" style={{ color: 'var(--ink-muted)' }}>
          Manage your administrator email, password, and authenticator-app two-factor authentication.
        </p>
      </div>

      {linkStatus?.linked && (
        <div
          className="ssm-card p-4 flex flex-wrap items-center justify-between gap-3"
          style={{ backgroundColor: 'var(--accent-soft)', borderColor: 'var(--accent)' }}
        >
          <div className="flex items-start gap-3 min-w-0">
            <Link2 className="h-5 w-5 shrink-0 mt-0.5" style={{ color: 'var(--accent)' }} />
            <div className="min-w-0">
              <div className="text-sm font-semibold">
                Linked two-way with {linkStatus.peer_name}
              </div>
              <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
                Email, password, and 2FA changes made here or in {linkStatus.peer_name} sync automatically across both panels.
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={switching}
            onClick={async () => {
              setSwitching(true);
              try {
                const ticket = await api.createSsoTicket();
                if (ticket.redirect_url) {
                  window.location.assign(ticket.redirect_url);
                } else if (linkStatus.peer_url) {
                  window.location.assign(
                    `${linkStatus.peer_url}/?sso=${encodeURIComponent(ticket.token)}`,
                  );
                }
              } finally {
                setSwitching(false);
              }
            }}
            className="ssm-btn-secondary text-xs shrink-0"
          >
            <ArrowRightLeft className="h-3.5 w-3.5" />
            {switching ? 'Switching...' : `Switch to ${linkStatus.peer_name}`}
          </button>
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-6 items-start">
        <form onSubmit={saveProfile} className="ssm-card p-6 space-y-4">
          <h2 className="text-base font-semibold">Profile & Password</h2>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Email</label>
            <input className="ssm-input" type="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Current Password (only needed to change password)</label>
            <input
              className="ssm-input"
              type="password"
              value={currentPassword}
              onChange={(e) => setCurrentPassword(e.target.value)}
            />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">New Password</label>
            <input
              className="ssm-input"
              type="password"
              minLength={8}
              value={newPassword}
              onChange={(e) => setNewPassword(e.target.value)}
            />
          </div>
          {profileMsg && (
            <p className="text-sm font-medium" style={{ color: 'var(--ok)' }}>
              {profileMsg}
            </p>
          )}
          {profileErr && (
            <p role="alert" className="ssm-alert">
              {profileErr}
            </p>
          )}
          <button type="submit" className="ssm-btn-primary" disabled={profileBusy}>
            {profileBusy ? 'Saving...' : 'Save changes'}
          </button>
        </form>

        <div className="ssm-card p-6 space-y-4">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-5 w-5" style={{ color: 'var(--accent)' }} />
            <h2 className="text-base font-semibold">Two-Factor Authentication (TOTP)</h2>
          </div>
          <p className="text-xs" style={{ color: 'var(--ink-muted)' }}>
            Protect your account with a 6-digit code from Google Authenticator, Authy, 1Password, or Bitwarden.
          </p>

          {totpMsg && (
            <p className="text-sm font-medium" style={{ color: 'var(--ok)' }}>
              {totpMsg}
            </p>
          )}
          {totpErr && (
            <p role="alert" className="ssm-alert">
              {totpErr}
            </p>
          )}

          {totpEnabled && !enrolling ? (
            <div className="space-y-4">
              <div
                className="inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-xs font-semibold"
                style={{
                  color: 'var(--ok)',
                  borderColor: 'var(--ok)',
                  backgroundColor: 'var(--surface-subtle)',
                }}
              >
                <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
                <span>2FA Enabled</span>
              </div>

              <div
                className="flex items-center justify-between gap-4 rounded-lg border p-3.5"
                style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
              >
                <div className="min-w-0">
                  <div className="text-sm font-medium">Passwordless Sign-In (2FA Code)</div>
                  <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
                    Allow signing in with email + 6-digit code without typing a password.
                  </p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={passwordlessTotp}
                  aria-label="Passwordless Sign-In (2FA Code)"
                  disabled={totpBusy}
                  onClick={() => void togglePasswordless(!passwordlessTotp)}
                  className="inline-flex items-center gap-2 shrink-0 cursor-pointer disabled:opacity-50"
                >
                  <span
                    className="text-[11px] font-semibold uppercase"
                    style={{ color: passwordlessTotp ? 'var(--accent)' : 'var(--ink-muted)' }}
                  >
                    {passwordlessTotp ? 'On' : 'Off'}
                  </span>
                  <span
                    className="relative inline-flex h-5 w-9 items-center rounded-full border transition-colors"
                    style={{
                      backgroundColor: passwordlessTotp ? 'var(--accent)' : 'var(--surface)',
                      borderColor: passwordlessTotp ? 'var(--accent)' : 'var(--border)',
                    }}
                  >
                    <span
                      className={`inline-block h-3.5 w-3.5 rounded-full bg-white shadow-sm transition-transform ${
                        passwordlessTotp ? 'translate-x-4' : 'translate-x-0.5'
                      }`}
                    />
                  </span>
                </button>
              </div>

              <div className="space-y-1.5 pt-2 border-t" style={{ borderColor: 'var(--border)' }}>
                <label className="text-xs font-medium block">Enter current 6-digit code to disable 2FA</label>
                <input
                  className="ssm-input font-mono"
                  inputMode="numeric"
                  placeholder="000000"
                  value={code}
                  onChange={(e) => setCode(e.target.value)}
                />
              </div>
              <button
                type="button"
                className="ssm-btn-danger"
                disabled={totpBusy || code.trim().length < 6}
                onClick={() => void disableTotp()}
              >
                Disable 2FA
              </button>
            </div>
          ) : enrolling ? (
            <div className="space-y-4">
              <div
                className="rounded-lg border p-4 space-y-3"
                style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
              >
                {qrSvg && (
                  <div className="flex flex-col items-center gap-2 py-1">
                    <div className="rounded-xl border bg-white p-3 shadow-xs">
                      <img
                        src={`data:image/svg+xml;utf8,${encodeURIComponent(qrSvg)}`}
                        alt="Authenticator QR Code"
                        width={192}
                        height={192}
                        className="block h-48 w-48"
                      />
                    </div>
                    <p className="text-xs text-center" style={{ color: 'var(--ink-muted)' }}>
                      Scan this QR code with Google Authenticator, Authy, 1Password, or Bitwarden.
                    </p>
                  </div>
                )}
                <div className="flex items-center justify-between gap-2">
                  <div className="text-xs font-medium">Authenticator Secret Key</div>
                  <button
                    type="button"
                    className="ssm-btn-secondary text-[11px] py-1 px-2"
                    onClick={() => {
                      void navigator.clipboard?.writeText(secret);
                      setCopiedSecret(true);
                      window.setTimeout(() => setCopiedSecret(false), 1800);
                    }}
                  >
                    {copiedSecret ? <Check className="h-3 w-3" /> : <Copy className="h-3 w-3" />}
                    {copiedSecret ? 'Copied' : 'Copy'}
                  </button>
                </div>
                <div className="font-mono text-sm font-semibold break-all">{secret}</div>
                <details className="text-xs" style={{ color: 'var(--ink-muted)' }}>
                  <summary className="cursor-pointer select-none">Manual Setup URI</summary>
                  <div className="font-mono text-[11px] break-all mt-1.5">{qrUri}</div>
                </details>
              </div>
              <div className="space-y-1.5">
                <label className="text-xs font-medium block">Verify 6-digit code</label>
                <input
                  className="ssm-input font-mono"
                  inputMode="numeric"
                  placeholder="000000"
                  value={code}
                  onChange={(e) => setCode(e.target.value)}
                />
              </div>
              <div className="flex gap-2">
                <button
                  type="button"
                  className="ssm-btn-primary"
                  disabled={totpBusy || code.trim().length < 6}
                  onClick={() => void confirmTotp()}
                >
                  Enable 2FA
                </button>
                <button
                  type="button"
                  className="ssm-btn-secondary"
                  disabled={totpBusy}
                  onClick={() => setEnrolling(false)}
                >
                  Cancel
                </button>
              </div>
            </div>
          ) : (
            <div className="space-y-3">
              <p className="text-sm" style={{ color: 'var(--ink-muted)' }}>
                Two-factor authentication is currently off.
              </p>
              <button type="button" className="ssm-btn-primary" disabled={totpBusy} onClick={() => void beginTotp()}>
                Set up 2FA
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
