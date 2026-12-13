import { Camera, Gamepad2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

interface ServerLogoProps {
  name: string;
  gameName?: string;
  templateId?: string;
  logoUrl?: string;
  hasCustomLogo?: boolean;
  size?: 'sm' | 'md' | 'lg';
  onQuickUpload?: (file: File) => void;
  uploading?: boolean;
}

const TEMPLATE_META: Record<string, { abbr: string; bg: string; fg: string }> = {
  project_zomboid: { abbr: 'PZ', bg: 'rgba(180, 83, 9, 0.16)', fg: '#d97706' },
  ark_se: { abbr: 'ARK', bg: 'rgba(16, 185, 129, 0.16)', fg: '#10b981' },
  palworld: { abbr: 'PAL', bg: 'rgba(59, 130, 246, 0.16)', fg: '#3b82f6' },
  valheim: { abbr: 'VAL', bg: 'rgba(14, 165, 233, 0.16)', fg: '#0ea5e9' },
};

function computeInitials(name: string, gameName?: string): string {
  const source = (name.trim() || gameName?.trim() || 'GS').replace(/[^a-zA-Z0-9\s]/g, ' ');
  const parts = source.split(/\s+/).filter(Boolean);
  if (parts.length >= 2) {
    return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
  }
  return source.slice(0, 2).toUpperCase() || 'GS';
}

export function ServerLogo({
  name,
  gameName,
  templateId,
  logoUrl,
  hasCustomLogo = false,
  size = 'md',
  onQuickUpload,
  uploading = false,
}: ServerLogoProps) {
  const [imgFailed, setImgFailed] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setImgFailed(false);
  }, [logoUrl]);

  const showImg = Boolean(logoUrl && !imgFailed);

  // Custom logos get a clean square frame; Steam header artwork gets a crisp landscape capsule.
  const dimClass =
    size === 'sm'
      ? showImg && !hasCustomLogo
        ? 'h-9 w-[72px]'
        : 'h-9 w-9'
      : size === 'lg'
        ? showImg && !hasCustomLogo
          ? 'h-14 w-[116px]'
          : 'h-14 w-14'
        : showImg && !hasCustomLogo
          ? 'h-12 w-[96px]'
          : 'h-12 w-12';

  const meta = templateId ? TEMPLATE_META[templateId] : undefined;
  const initials = meta?.abbr ?? computeInitials(name, gameName);

  const inner = (
    <div
      className={`${dimClass} relative rounded-xl overflow-hidden border shrink-0 flex items-center justify-center select-none`}
      style={{
        borderColor: 'var(--border)',
        backgroundColor: showImg ? 'var(--surface-subtle)' : (meta?.bg ?? 'var(--accent-soft)'),
        color: meta?.fg ?? 'var(--accent)',
      }}
    >
      {showImg ? (
        <img
          src={logoUrl}
          alt={`${name} logo`}
          className="h-full w-full object-cover"
          onError={() => setImgFailed(true)}
        />
      ) : initials ? (
        <span className={`font-bold tracking-tight ${size === 'sm' ? 'text-xs' : size === 'lg' ? 'text-base' : 'text-sm'}`}>
          {initials}
        </span>
      ) : (
        <Gamepad2 className={size === 'sm' ? 'h-4 w-4' : 'h-5 w-5'} />
      )}

      {onQuickUpload && (
        <span
          className="absolute inset-0 bg-black/50 text-white flex items-center justify-center opacity-0 group-hover/logo:opacity-100 transition-opacity"
          aria-hidden="true"
        >
          <Camera className="h-4 w-4" />
        </span>
      )}
    </div>
  );

  if (!onQuickUpload) {
    return inner;
  }

  return (
    <>
      <input
        ref={inputRef}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        className="hidden"
        onChange={(e) => {
          const f = e.target.files?.[0];
          if (f) onQuickUpload(f);
          e.target.value = '';
        }}
      />
      <button
        type="button"
        disabled={uploading}
        onClick={() => inputRef.current?.click()}
        title="Click to upload a custom server logo (PNG, JPG, WebP, GIF)"
        className="group/logo cursor-pointer rounded-xl focus:outline-none focus:ring-2"
        style={{ opacity: uploading ? 0.6 : 1 }}
      >
        {inner}
      </button>
    </>
  );
}
