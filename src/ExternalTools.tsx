import { useEffect, useRef, useState } from "react";
import { Check, FileCode2, FolderOpen, Terminal, X } from "lucide-react";
import { api } from "./api";
import { Dialog } from "./Dialog";
import { IconButton } from "./IconButton";
import { errorText, type ToolCandidate, type ToolSuggestions } from "./types";

const emptySuggestions: ToolSuggestions = { terminals: [], editors: [] };

function ToolField({
  id,
  label,
  icon: Icon,
  value,
  disabled,
  candidates,
  onChange,
  onBrowse,
}: {
  id: string;
  label: string;
  icon: typeof Terminal;
  value: string;
  disabled: boolean;
  candidates: ToolCandidate[];
  onChange: (value: string) => void;
  onBrowse: () => void;
}) {
  return (
    <section className="tool-section">
      <div className="tool-section-header">
        <Icon size={15} aria-hidden="true" />
        <label htmlFor={id}>{label}</label>
      </div>
      <div className="tool-input-row">
        <input
          id={id}
          disabled={disabled}
          value={value}
          placeholder="留空则自动识别"
          spellCheck={false}
          onChange={(e) => onChange(e.target.value)}
        />
        {value && (
          <IconButton
            type="button"
            label={`清空${label}`}
            icon={X}
            disabled={disabled}
            onClick={() => onChange("")}
          />
        )}
        <IconButton
          type="button"
          label={`浏览${label}`}
          icon={FolderOpen}
          disabled={disabled}
          onClick={onBrowse}
        />
      </div>
      {candidates.length > 0 && (
        <div
          className="tool-suggestions"
          role="group"
          aria-label={`${label}建议`}
        >
          {candidates.map((item) => {
            const active = value.trim() === item.path;
            return (
              <button
                key={`${item.name}:${item.path}`}
                type="button"
                className={`tool-chip ${item.installed ? "installed" : "uninstalled"} ${active ? "active" : ""}`}
                disabled={disabled}
                aria-pressed={active}
                title={item.path}
                onClick={() => onChange(item.path)}
              >
                <span
                  className={`tool-chip-dot ${item.installed ? "installed" : ""}`}
                  aria-hidden="true"
                />
                <span className="tool-chip-name">{item.name}</span>
                {item.isDefault ? (
                  <span className="tool-chip-tag">默认</span>
                ) : item.installed ? (
                  <span className="tool-chip-tag">已检测</span>
                ) : null}
                {active && <Check size={12} aria-hidden="true" />}
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}

export function ToolSettingsDialog({ onClose }: { onClose: () => void }) {
  const [settings, setSettings] = useState<{
    terminal: string;
    editor: string;
  } | null>(null);
  const [suggestions, setSuggestions] =
    useState<ToolSuggestions>(emptySuggestions);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [retry, setRetry] = useState(0);
  const active = useRef(true);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  useEffect(() => {
    let cancelled = false;
    setError("");
    const suggestionsPromise = api.toolSuggestions
      ? api.toolSuggestions().catch(() => emptySuggestions)
      : Promise.resolve(emptySuggestions);
    void Promise.all([api.toolSettings(), suggestionsPromise])
      .then(([value, suggested]) => {
        if (!cancelled) {
          setSettings(value);
          setSuggestions(suggested ?? emptySuggestions);
        }
      })
      .catch((e) => {
        if (!cancelled) setError(errorText(e));
      });
    return () => {
      cancelled = true;
    };
  }, [retry]);

  async function pick(field: "terminal" | "editor") {
    if (!api.pickTool || busy) return;
    try {
      const picked = await api.pickTool();
      if (typeof picked === "string" && active.current) {
        setSettings((old) => (old ? { ...old, [field]: picked } : old));
        setError("");
      }
    } catch (e) {
      if (active.current) setError(errorText(e));
    }
  }

  return (
    <Dialog label="外部工具设置" onClose={onClose}>
      <form
        className="modal tool-settings-modal"
        onClick={(e) => e.stopPropagation()}
        onSubmit={(e) => {
          e.preventDefault();
          if (!settings || busy) return;
          setBusy(true);
          setError("");
          void api
            .saveToolSettings(settings)
            .then(() => {
              if (active.current) onClose();
            })
            .catch((e) => {
              if (active.current) setError(errorText(e));
            })
            .finally(() => {
              if (active.current) setBusy(false);
            });
        }}
      >
        <div className="inspector-heading">
          <h2>外部工具设置</h2>
          <IconButton
            type="button"
            label="关闭外部工具设置"
            icon={X}
            disabled={busy}
            onClick={onClose}
          />
        </div>
        {settings ? (
          <div className="tool-sections">
            <ToolField
              id="tool-terminal-path"
              label="终端可执行文件"
              icon={Terminal}
              value={settings.terminal}
              disabled={busy}
              candidates={suggestions.terminals}
              onChange={(terminal) => setSettings({ ...settings, terminal })}
              onBrowse={() => void pick("terminal")}
            />
            <ToolField
              id="tool-editor-path"
              label="编辑器可执行文件"
              icon={FileCode2}
              value={settings.editor}
              disabled={busy}
              candidates={suggestions.editors}
              onChange={(editor) => setSettings({ ...settings, editor })}
              onBrowse={() => void pick("editor")}
            />
          </div>
        ) : (
          !error && <p className="muted">正在读取设置…</p>
        )}
        {error && (
          <p role="alert" className="error-text">
            {error}
          </p>
        )}
        {!settings && error && (
          <button type="button" onClick={() => setRetry((n) => n + 1)}>
            重试读取设置
          </button>
        )}
        <div className="modal-actions">
          <button type="button" onClick={onClose}>
            取消
          </button>
          <button className="primary" disabled={!settings || busy}>
            保存
          </button>
        </div>
      </form>
    </Dialog>
  );
}
