import {
  Eye,
  EyeOff,
  Filter,
  RotateCcw,
  Save,
  Search,
  Skull,
  SlidersHorizontal,
  Sparkles,
  Wrench,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type {
  ConfigField,
  GameConfigResponse,
  GameServer,
  SandboxSelectOption,
} from '../api/types';

type ConfigSectionTab = 'essentials' | 'zombies' | 'sandbox' | 'advanced';

interface UnifiedParamItem {
  store: 'ini' | 'sandbox';
  key: string;
  rawKey: string;
  title: string;
  section?: string;
  description: string;
  fieldType: 'boolean' | 'select' | 'password' | 'number' | 'text';
  options?: SandboxSelectOption[];
  trueVal?: string;
  falseVal?: string;
}

function fallbackTitle(key: string): string {
  return key
    .replace(/_/g, ' ')
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2')
    .trim();
}

function ToggleSwitch({
  id,
  label,
  checked,
  onChange,
}: {
  id: string;
  label: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className="inline-flex items-center gap-2 shrink-0 cursor-pointer group"
    >
      <span
        className="text-[11px] font-semibold tracking-wide uppercase"
        style={{ color: checked ? 'var(--accent)' : 'var(--ink-muted)' }}
      >
        {checked ? 'On' : 'Off'}
      </span>
      <span
        className="relative inline-flex h-5 w-9 items-center rounded-full border transition-colors"
        style={{
          backgroundColor: checked ? 'var(--accent)' : 'var(--surface-subtle)',
          borderColor: checked ? 'var(--accent)' : 'var(--border)',
        }}
      >
        <span
          className={`inline-block h-3.5 w-3.5 rounded-full bg-white shadow-sm transition-transform ${
            checked ? 'translate-x-4' : 'translate-x-0.5'
          }`}
        />
      </span>
    </button>
  );
}

function ConfigParamCard({
  item,
  value,
  isDirty,
  revealed,
  onToggleReveal,
  onChange,
  onReset,
}: {
  item: UnifiedParamItem;
  value: string;
  isDirty: boolean;
  revealed: boolean;
  onToggleReveal?: () => void;
  onChange: (next: string) => void;
  onReset: () => void;
}) {
  const inputId = `param-${item.store}-${item.key}`;
  const isBool = item.fieldType === 'boolean';
  const checked = value.toLowerCase() === 'true' || value === '1';

  return (
    <div
      className="flex flex-col justify-between gap-2.5 p-3.5 rounded-xl border transition-colors"
      style={{
        backgroundColor: isDirty ? 'var(--accent-soft)' : 'var(--surface)',
        borderColor: isDirty ? 'var(--accent)' : 'var(--border)',
      }}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex items-center flex-wrap gap-1.5">
            <label htmlFor={inputId} className="text-sm font-semibold leading-snug cursor-pointer">
              {item.title}
            </label>
            {isDirty && (
              <span
                className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded"
                style={{ backgroundColor: 'var(--accent)', color: 'var(--accent-ink)' }}
              >
                Edited
              </span>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            {item.section && (
              <span
                className="text-[11px] font-medium px-1.5 py-0.5 rounded"
                style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--accent)' }}
              >
                {item.section}
              </span>
            )}
            <span
              className="text-[11px] font-mono px-1.5 py-0.5 rounded"
              style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink-muted)' }}
            >
              {item.rawKey}
            </span>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {isDirty && (
            <button
              type="button"
              onClick={onReset}
              title="Revert this setting"
              aria-label={`Revert ${item.title}`}
              className="p-1 rounded hover:opacity-80 cursor-pointer"
              style={{ color: 'var(--ink-muted)' }}
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
          )}
          {isBool && (
            <ToggleSwitch
              id={inputId}
              label={item.title}
              checked={checked}
              onChange={(next) =>
                onChange(next ? (item.trueVal ?? 'true') : (item.falseVal ?? 'false'))
              }
            />
          )}
        </div>
      </div>

      {item.description && (
        <p className="text-xs leading-relaxed" style={{ color: 'var(--ink-muted)' }}>
          {item.description}
        </p>
      )}

      {!isBool && (
        <div className="relative flex items-center">
          {item.fieldType === 'select' && item.options && item.options.length > 0 ? (
            <select
              id={inputId}
              className="ssm-input text-xs py-1.5 w-full cursor-pointer"
              value={value}
              onChange={(e) => onChange(e.target.value)}
            >
              {!item.options.some((o) => o.value === value) && (
                <option value={value}>{value} (Custom)</option>
              )}
              {item.options.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.value} — {opt.label}
                </option>
              ))}
            </select>
          ) : (
            <>
              <input
                id={inputId}
                className={`ssm-input text-xs py-1.5 w-full ${
                  item.fieldType === 'number' || item.fieldType === 'password' ? 'font-mono' : ''
                } ${item.fieldType === 'password' ? 'pr-9' : ''}`}
                type={item.fieldType === 'password' && !revealed ? 'password' : 'text'}
                inputMode={item.fieldType === 'number' ? 'decimal' : undefined}
                value={value}
                placeholder={item.fieldType === 'password' ? 'Leave blank for no password' : ''}
                onChange={(e) => onChange(e.target.value)}
              />
              {item.fieldType === 'password' && onToggleReveal && (
                <button
                  type="button"
                  onClick={onToggleReveal}
                  className="absolute right-2.5 p-1 cursor-pointer"
                  style={{ color: 'var(--ink-muted)' }}
                  aria-label={revealed ? 'Hide password' : 'Show password'}
                >
                  {revealed ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
                </button>
              )}
            </>
          )}
        </div>
      )}
    </div>
  );
}

export function GameConfigTab({
  server,
  onSaved,
}: {
  server: GameServer;
  onSaved?: () => void;
}) {
  const [config, setConfig] = useState<GameConfigResponse | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const [initialValues, setInitialValues] = useState<Record<string, string>>({});
  const [sandboxValues, setSandboxValues] = useState<Record<string, string>>({});
  const [initialSandboxValues, setInitialSandboxValues] = useState<Record<string, string>>({});
  const [showPasswords, setShowPasswords] = useState<Record<string, boolean>>({});
  const [activeTab, setActiveTab] = useState<ConfigSectionTab>('essentials');
  const [sandboxSectionFilter, setSandboxSectionFilter] = useState<string>('ALL');
  const [searchQuery, setSearchQuery] = useState('');
  const [modifiedOnly, setModifiedOnly] = useState(false);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [savedMsg, setSavedMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.getGameConfig(server.id);
      setConfig(res);
      const merged: Record<string, string> = { ...res.all_values };
      for (const f of res.fields) {
        if (merged[f.key] === undefined) merged[f.key] = f.value;
      }
      const sb = { ...(res.sandbox?.all_values ?? {}) };
      setValues(merged);
      setInitialValues(merged);
      setSandboxValues(sb);
      setInitialSandboxValues(sb);
      setError(null);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to load game parameters');
    } finally {
      setLoading(false);
    }
  }, [server.id]);

  useEffect(() => {
    void load();
  }, [load]);

  const categories = useMemo(() => {
    if (!config) return [];
    const grouped = new Map<string, ConfigField[]>();
    for (const f of config.fields) {
      const arr = grouped.get(f.category) ?? [];
      arr.push(f);
      grouped.set(f.category, arr);
    }
    return Array.from(grouped.entries());
  }, [config]);

  const knownKeys = useMemo(() => new Set(config?.fields.map((f) => f.key) ?? []), [config]);
  const knownSandboxKeys = useMemo(
    () => new Set(config?.sandbox?.highlighted_fields.map((f) => f.key) ?? []),
    [config?.sandbox?.highlighted_fields],
  );

  const iniFieldToItem = useCallback(
    (f: ConfigField): UnifiedParamItem => {
      const isPalworld = server.template_id === 'palworld';
      const normalizedType =
        f.field_type === 'boolean' || f.field_type === 'password' || f.field_type === 'number'
          ? f.field_type
          : 'text';
      return {
        store: 'ini',
        key: f.key,
        rawKey: f.key,
        title: f.label,
        description: f.description,
        fieldType: normalizedType,
        trueVal: isPalworld ? 'True' : 'true',
        falseVal: isPalworld ? 'False' : 'false',
      };
    },
    [server.template_id],
  );

  const sandboxHighlightedItems = useMemo<UnifiedParamItem[]>(() => {
    const list = config?.sandbox?.highlighted_fields ?? [];
    return list.map((sf) => ({
      store: 'sandbox',
      key: sf.key,
      rawKey: sf.raw_key,
      title: sf.label,
      section: sf.section,
      description: sf.description,
      fieldType:
        sf.field_type === 'boolean' || sf.field_type === 'select' || sf.field_type === 'number'
          ? sf.field_type
          : 'text',
      options: sf.options,
      trueVal: 'true',
      falseVal: 'false',
    }));
  }, [config?.sandbox?.highlighted_fields]);

  const extraSandboxItems = useMemo<UnifiedParamItem[]>(() => {
    const metaMap = config?.sandbox?.all_meta ?? {};
    return Object.keys(sandboxValues)
      .filter((k) => !knownSandboxKeys.has(k))
      .sort((a, b) => a.localeCompare(b))
      .map((k) => {
        const meta = metaMap[k];
        const ft = meta?.field_type ?? 'text';
        return {
          store: 'sandbox',
          key: k,
          rawKey: meta?.raw_key || k,
          title: meta?.title || fallbackTitle(k),
          section: meta?.section || 'World & Sandbox',
          description: meta?.description ?? '',
          fieldType:
            ft === 'boolean' || ft === 'select' || ft === 'number' ? ft : 'text',
          options: meta?.options ?? [],
          trueVal: 'true',
          falseVal: 'false',
        };
      });
  }, [sandboxValues, knownSandboxKeys, config?.sandbox?.all_meta]);

  const extraIniItems = useMemo<UnifiedParamItem[]>(() => {
    const metaMap = config?.all_meta ?? {};
    return Object.keys(values)
      .filter((k) => !knownKeys.has(k))
      .sort((a, b) => a.localeCompare(b))
      .map((k) => {
        const v = values[k] ?? '';
        const meta = metaMap[k];
        const isBool = v === 'true' || v === 'false' || v === 'True' || v === 'False';
        const preservesCase = v === 'True' || v === 'False';
        return {
          store: 'ini',
          key: k,
          rawKey: k,
          title: meta?.title || fallbackTitle(k),
          description: meta?.description ?? '',
          fieldType: isBool ? 'boolean' : 'text',
          trueVal: preservesCase ? 'True' : 'true',
          falseVal: preservesCase ? 'False' : 'false',
        };
      });
  }, [values, knownKeys, config?.all_meta]);

  const sandboxSections = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of extraSandboxItems) {
      const sec = item.section || 'World & Sandbox';
      counts.set(sec, (counts.get(sec) ?? 0) + 1);
    }
    const coreOrder = [
      'World & Sandbox',
      'ZombieConfig',
      'ZombieLore',
      'MultiplierConfig',
      'Map',
      'Basement',
    ];
    return Array.from(counts.entries()).sort(([a], [b]) => {
      const ia = coreOrder.indexOf(a);
      const ib = coreOrder.indexOf(b);
      if (ia !== -1 && ib !== -1) return ia - ib;
      if (ia !== -1) return -1;
      if (ib !== -1) return 1;
      return a.localeCompare(b);
    });
  }, [extraSandboxItems]);

  const dirtyIniKeys = useMemo(() => {
    const s = new Set<string>();
    for (const k of Object.keys(values)) {
      if ((values[k] ?? '') !== (initialValues[k] ?? '')) s.add(k);
    }
    return s;
  }, [values, initialValues]);

  const dirtySandboxKeys = useMemo(() => {
    const s = new Set<string>();
    for (const k of Object.keys(sandboxValues)) {
      if ((sandboxValues[k] ?? '') !== (initialSandboxValues[k] ?? '')) s.add(k);
    }
    return s;
  }, [sandboxValues, initialSandboxValues]);

  const totalDirtyCount = dirtyIniKeys.size + dirtySandboxKeys.size;

  function isItemDirty(item: UnifiedParamItem): boolean {
    return item.store === 'ini'
      ? dirtyIniKeys.has(item.key)
      : dirtySandboxKeys.has(item.key);
  }

  function itemValue(item: UnifiedParamItem): string {
    return item.store === 'ini'
      ? (values[item.key] ?? '')
      : (sandboxValues[item.key] ?? '');
  }

  function updateItemValue(item: UnifiedParamItem, next: string) {
    setSavedMsg(null);
    if (item.store === 'ini') {
      setValues((prev) => ({ ...prev, [item.key]: next }));
    } else {
      setSandboxValues((prev) => ({ ...prev, [item.key]: next }));
    }
  }

  function resetItemValue(item: UnifiedParamItem) {
    if (item.store === 'ini') {
      setValues((prev) => ({ ...prev, [item.key]: initialValues[item.key] ?? '' }));
    } else {
      setSandboxValues((prev) => ({
        ...prev,
        [item.key]: initialSandboxValues[item.key] ?? '',
      }));
    }
  }

  function discardAllChanges() {
    setValues(initialValues);
    setSandboxValues(initialSandboxValues);
    setModifiedOnly(false);
    setSavedMsg(null);
    setError(null);
  }

  function matchesFilter(item: UnifiedParamItem, query: string): boolean {
    if (modifiedOnly && !isItemDirty(item)) return false;
    if (!query) return true;
    const val = itemValue(item).toLowerCase();
    return (
      item.title.toLowerCase().includes(query) ||
      item.key.toLowerCase().includes(query) ||
      item.rawKey.toLowerCase().includes(query) ||
      (item.section ?? '').toLowerCase().includes(query) ||
      item.description.toLowerCase().includes(query) ||
      val.includes(query)
    );
  }

  async function onSubmit(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    setSavedMsg(null);
    setError(null);
    try {
      const res = await api.saveGameConfig(
        server.id,
        values,
        config?.sandbox?.exists ? sandboxValues : undefined,
      );
      setConfig(res);
      const merged: Record<string, string> = { ...res.all_values };
      for (const f of res.fields) {
        if (merged[f.key] === undefined) merged[f.key] = f.value;
      }
      setValues(merged);
      setInitialValues(merged);
      if (res.sandbox?.all_values) {
        const sb = { ...res.sandbox.all_values };
        setSandboxValues(sb);
        setInitialSandboxValues(sb);
      }
      setModifiedOnly(false);
      onSaved?.();
      const sbNote = res.sandbox?.exists ? ` & ${res.sandbox.file_path}` : '';
      setSavedMsg(
        `Saved changes to ${res.file_path}${sbNote}. Restart the server for changes to take effect.`,
      );
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to save game parameters');
    } finally {
      setSaving(false);
    }
  }

  if (loading) {
    return (
      <div className="ssm-card p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
        Loading game server parameters...
      </div>
    );
  }

  if (!config || config.fields.length === 0) {
    return (
      <div className="ssm-card p-6 space-y-2">
        <h3 className="font-semibold text-base">Custom Game Parameters</h3>
        <p className="text-sm" style={{ color: 'var(--ink-muted)' }}>
          This custom server doesn&apos;t use a built-in config schema. Edit config files directly in the{' '}
          <strong>Files</strong> tab or environment variables in <strong>Container &amp; Runtime</strong>.
        </p>
      </div>
    );
  }

  const sandbox = config.sandbox;
  const hasSandbox = Boolean(sandbox && sandbox.exists);
  const q = searchQuery.trim().toLowerCase();
  const isUnifiedFilterMode = Boolean(q) || modifiedOnly;

  const essentialGroups = categories.map(([cat, fields]) => ({
    cat,
    items: fields.map(iniFieldToItem),
  }));

  const filteredEssentialGroups = essentialGroups
    .map((g) => ({ cat: g.cat, items: g.items.filter((it) => matchesFilter(it, q)) }))
    .filter((g) => g.items.length > 0);
  const filteredZombieItems = sandboxHighlightedItems.filter((it) => matchesFilter(it, q));
  const filteredExtraSandboxItems = extraSandboxItems.filter((it) => {
    if (!isUnifiedFilterMode && sandboxSectionFilter !== 'ALL') {
      if ((it.section || 'World & Sandbox') !== sandboxSectionFilter) return false;
    }
    return matchesFilter(it, q);
  });
  const filteredExtraIniItems = extraIniItems.filter((it) => matchesFilter(it, q));

  const unifiedMatchCount =
    filteredEssentialGroups.reduce((acc, g) => acc + g.items.length, 0) +
    filteredZombieItems.length +
    filteredExtraSandboxItems.length +
    filteredExtraIniItems.length;

  const sectionTabs: { id: ConfigSectionTab; label: string; count: number; icon: typeof SlidersHorizontal }[] = [
    {
      id: 'essentials',
      label: 'Essentials',
      count: config.fields.length,
      icon: SlidersHorizontal,
    },
    ...(hasSandbox
      ? [
          {
            id: 'zombies' as const,
            label: 'Zombies & Lore',
            count: sandboxHighlightedItems.length,
            icon: Skull,
          },
          {
            id: 'sandbox' as const,
            label: 'Sandbox & Mods',
            count: extraSandboxItems.length,
            icon: Sparkles,
          },
        ]
      : []),
    ...(extraIniItems.length > 0
      ? [
          {
            id: 'advanced' as const,
            label: 'Advanced INI',
            count: extraIniItems.length,
            icon: Wrench,
          },
        ]
      : []),
  ];

  const renderGrid = (items: UnifiedParamItem[]) => (
    <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
      {items.map((item) => (
        <ConfigParamCard
          key={`${item.store}:${item.key}`}
          item={item}
          value={itemValue(item)}
          isDirty={isItemDirty(item)}
          revealed={Boolean(showPasswords[item.key])}
          onToggleReveal={
            item.fieldType === 'password'
              ? () =>
                  setShowPasswords((prev) => ({
                    ...prev,
                    [item.key]: !prev[item.key],
                  }))
              : undefined
          }
          onChange={(next) => updateItemValue(item, next)}
          onReset={() => resetItemValue(item)}
        />
      ))}
    </div>
  );

  return (
    <form onSubmit={onSubmit} className="space-y-4">
      <div
        className="sticky top-0 z-30 -mx-1 px-1 pt-2 pb-1.5"
        style={{ backgroundColor: 'var(--bg)' }}
      >
        <div
          className="ssm-card p-4 sm:p-5 space-y-3.5 shadow-md"
          style={{ backgroundColor: 'var(--surface)' }}
        >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="flex items-center flex-wrap gap-2">
              <SlidersHorizontal className="h-4 w-4" style={{ color: 'var(--accent)' }} />
              <h3 className="font-semibold text-base">Server Configuration</h3>
              {totalDirtyCount > 0 && (
                <span
                  className="text-[11px] font-semibold px-2 py-0.5 rounded-full"
                  style={{ backgroundColor: 'var(--accent-soft)', color: 'var(--accent)' }}
                >
                  {totalDirtyCount} unsaved {totalDirtyCount === 1 ? 'change' : 'changes'}
                </span>
              )}
            </div>
            <p className="text-xs mt-0.5 font-mono truncate" style={{ color: 'var(--ink-muted)' }}>
              {config.file_path}
              {!config.exists ? ' (will be created on save)' : ''}
              {sandbox?.exists ? ` + ${sandbox.file_path}` : ''}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {totalDirtyCount > 0 && (
              <button
                type="button"
                className="ssm-btn-secondary text-xs py-1.5 px-3"
                disabled={saving}
                onClick={discardAllChanges}
              >
                <RotateCcw className="h-3.5 w-3.5" />
                Discard
              </button>
            )}
            <button type="submit" className="ssm-btn-primary text-xs py-2 px-4" disabled={saving}>
              <Save className="h-4 w-4" />
              {saving
                ? 'Saving...'
                : totalDirtyCount > 0
                  ? `Save Changes (${totalDirtyCount})`
                  : 'Save Parameters'}
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="relative flex-1 min-w-[220px]">
            <Search
              className="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: 'var(--ink-muted)' }}
            />
            <input
              className="ssm-input pl-9 pr-8 text-xs py-2"
              placeholder="Search all settings (e.g. Password, Respawn, Loot, Helicopter, Safehouse, XP)..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery('')}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 p-0.5 cursor-pointer"
                style={{ color: 'var(--ink-muted)' }}
                aria-label="Clear search"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>

          <button
            type="button"
            onClick={() => setModifiedOnly((prev) => !prev)}
            className="ssm-btn-secondary text-xs py-2 px-3 shrink-0"
            style={
              modifiedOnly
                ? {
                    backgroundColor: 'var(--accent-soft)',
                    borderColor: 'var(--accent)',
                    color: 'var(--accent)',
                  }
                : undefined
            }
          >
            <Filter className="h-3.5 w-3.5" />
            Edited only {totalDirtyCount > 0 ? `(${totalDirtyCount})` : ''}
          </button>
        </div>

        {!isUnifiedFilterMode && (
          <div
            className="flex flex-wrap gap-1 p-1 rounded-xl border"
            style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
            role="tablist"
            aria-label="Server config sections"
          >
            {sectionTabs.map((t) => {
              const Icon = t.icon;
              const selected = activeTab === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  onClick={() => setActiveTab(t.id)}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition-colors cursor-pointer"
                  style={{
                    backgroundColor: selected ? 'var(--surface)' : 'transparent',
                    color: selected ? 'var(--accent)' : 'var(--ink-muted)',
                  }}
                >
                  <Icon className="h-3.5 w-3.5" />
                  <span>{t.label}</span>
                  <span
                    className="font-mono text-[11px] px-1.5 py-0.5 rounded-full"
                    style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink-muted)' }}
                  >
                    {t.count}
                  </span>
                </button>
              );
            })}
          </div>
        )}
        </div>
      </div>

      {savedMsg && (
        <div
          className="ssm-card px-4 py-3 text-sm font-medium"
          style={{ color: 'var(--ok)', borderColor: 'var(--ok)' }}
        >
          {savedMsg}
        </div>
      )}
      {error && (
        <div
          className="ssm-card px-4 py-3 text-sm font-medium"
          style={{ color: 'var(--danger)', borderColor: 'var(--danger)' }}
        >
          {error}
        </div>
      )}

      {isUnifiedFilterMode ? (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2 px-1">
            <span className="text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              Showing {unifiedMatchCount} matching{' '}
              {unifiedMatchCount === 1 ? 'parameter' : 'parameters'}
              {q ? ` for "${searchQuery.trim()}"` : ''}
              {modifiedOnly ? ' (edited only)' : ''}
            </span>
            <button
              type="button"
              className="text-xs font-medium cursor-pointer underline"
              style={{ color: 'var(--accent)' }}
              onClick={() => {
                setSearchQuery('');
                setModifiedOnly(false);
              }}
            >
              Reset filters
            </button>
          </div>

          {unifiedMatchCount === 0 ? (
            <div className="ssm-card p-8 text-center space-y-2">
              <p className="text-sm font-medium">No matching settings found</p>
              <p className="text-xs" style={{ color: 'var(--ink-muted)' }}>
                {modifiedOnly
                  ? 'You have no unsaved edits matching the current filter.'
                  : 'Try another keyword like Respawn, Loot, Safehouse, XP, Password, or a mod name.'}
              </p>
            </div>
          ) : (
            <>
              {filteredEssentialGroups.map((g) => (
                <div key={g.cat} className="ssm-card p-5 space-y-3.5">
                  <h4 className="font-semibold text-sm">{g.cat}</h4>
                  {renderGrid(g.items)}
                </div>
              ))}
              {filteredZombieItems.length > 0 && (
                <div className="ssm-card p-5 space-y-3.5">
                  <div className="flex items-center gap-2">
                    <Skull className="h-4 w-4" style={{ color: 'var(--accent)' }} />
                    <h4 className="font-semibold text-sm">Zombie Spawning, Population &amp; Lore</h4>
                  </div>
                  {renderGrid(filteredZombieItems)}
                </div>
              )}
              {filteredExtraSandboxItems.length > 0 && (
                <div className="ssm-card p-5 space-y-3.5">
                  <h4 className="font-semibold text-sm">
                    Sandbox &amp; Mod Parameters ({filteredExtraSandboxItems.length})
                  </h4>
                  {renderGrid(filteredExtraSandboxItems)}
                </div>
              )}
              {filteredExtraIniItems.length > 0 && (
                <div className="ssm-card p-5 space-y-3.5">
                  <h4 className="font-semibold text-sm">
                    Advanced INI Parameters ({filteredExtraIniItems.length})
                  </h4>
                  {renderGrid(filteredExtraIniItems)}
                </div>
              )}
            </>
          )}
        </div>
      ) : (
        <>
          {activeTab === 'essentials' && (
            <div className="space-y-4">
              {essentialGroups.map((g) => (
                <div key={g.cat} className="ssm-card p-5 space-y-4">
                  <h4 className="font-semibold text-sm">{g.cat}</h4>
                  {renderGrid(g.items)}
                </div>
              ))}
            </div>
          )}

          {activeTab === 'zombies' && hasSandbox && (
            <div className="ssm-card p-5 space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <div className="flex items-center gap-2">
                    <Skull className="h-4 w-4" style={{ color: 'var(--accent)' }} />
                    <h4 className="font-semibold text-sm">Zombie Spawning, Population &amp; Lore</h4>
                  </div>
                  <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
                    Control population size, respawn hours (set above 0 to enable respawns), migration,
                    and zombie traits.
                  </p>
                </div>
                <button
                  type="button"
                  className="ssm-btn-secondary text-xs py-1.5 px-3"
                  onClick={() => {
                    setSandboxSectionFilter('ZombieLore');
                    setActiveTab('sandbox');
                  }}
                >
                  More Zombie Lore &amp; Config keys
                </button>
              </div>
              {renderGrid(sandboxHighlightedItems)}
            </div>
          )}

          {activeTab === 'sandbox' && hasSandbox && (
            <div className="ssm-card p-5 space-y-4">
              <div className="space-y-1">
                <h4 className="font-semibold text-sm">Sandbox &amp; Mod Parameters</h4>
                <p className="text-xs" style={{ color: 'var(--ink-muted)' }}>
                  Pick a section below (including installed mods) or use the search bar above to find any
                  setting in {sandbox?.file_path}.
                </p>
              </div>

              <div className="flex flex-wrap gap-1.5">
                <button
                  type="button"
                  onClick={() => setSandboxSectionFilter('ALL')}
                  className="px-2.5 py-1 rounded-full text-xs font-medium border cursor-pointer transition-colors"
                  style={{
                    backgroundColor:
                      sandboxSectionFilter === 'ALL' ? 'var(--accent)' : 'var(--surface-subtle)',
                    borderColor:
                      sandboxSectionFilter === 'ALL' ? 'var(--accent)' : 'var(--border)',
                    color: sandboxSectionFilter === 'ALL' ? 'var(--accent-ink)' : 'var(--ink)',
                  }}
                >
                  All Sections ({extraSandboxItems.length})
                </button>
                {sandboxSections.map(([sec, count]) => {
                  const selected = sandboxSectionFilter === sec;
                  return (
                    <button
                      key={sec}
                      type="button"
                      onClick={() => setSandboxSectionFilter(sec)}
                      className="px-2.5 py-1 rounded-full text-xs font-medium border cursor-pointer transition-colors"
                      style={{
                        backgroundColor: selected ? 'var(--accent)' : 'var(--surface-subtle)',
                        borderColor: selected ? 'var(--accent)' : 'var(--border)',
                        color: selected ? 'var(--accent-ink)' : 'var(--ink)',
                      }}
                    >
                      {sec} ({count})
                    </button>
                  );
                })}
              </div>

              {renderGrid(filteredExtraSandboxItems)}
            </div>
          )}

          {activeTab === 'advanced' && (
            <div className="ssm-card p-5 space-y-4">
              <div>
                <h4 className="font-semibold text-sm">
                  Advanced INI Parameters ({extraIniItems.length})
                </h4>
                <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
                  Remaining keys from {config.file_path}. Common settings stay in Essentials.
                </p>
              </div>
              {renderGrid(extraIniItems)}
            </div>
          )}
        </>
      )}
    </form>
  );
}
