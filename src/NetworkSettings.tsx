import { useEffect, useState } from "react";
import {
  ArrowRight,
  Check,
  Globe2,
  Info,
  LoaderCircle,
  Network,
  Plus,
  RefreshCw,
  Route,
  ShieldCheck,
  Tags,
  X,
} from "lucide-react";
import { api } from "./api";
import { Dialog } from "./Dialog";
import { IconButton } from "./IconButton";
import { errorText, type NetworkSettings } from "./types";

type Settings = NetworkSettings;
const domains = (value: string) => [
  ...new Set(
    value
      .split(/[,，\s]+/)
      .filter(Boolean)
      .map((host) => host.toLowerCase()),
  ),
];

export function NetworkSettingsDialog({ onClose }: { onClose: () => void }) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [saved, setSaved] = useState<Settings | null>(null);
  const [manual, setManual] = useState(false);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let cancelled = false;
    setError("");
    void api
      .networkSettings()
      .then((value) => {
        if (!cancelled) {
          const loaded = { ...value, fetchTags: value.fetchTags ?? true };
          setSettings(loaded);
          setSaved(loaded);
          setManual(Boolean(value.proxy));
        }
      })
      .catch((e) => {
        if (!cancelled) setError(errorText(e));
      });
    return () => {
      cancelled = true;
    };
  }, [retry]);
  const hosts = domains(settings?.bypass ?? "");
  const next: Settings = {
    proxy: manual ? (settings?.proxy.trim() ?? "") : "",
    bypass: domains([...hosts, draft].join(",")).join(","),
    fetchTags: settings?.fetchTags ?? true,
  };
  const dirty =
    saved &&
    (next.proxy !== saved.proxy ||
      next.bypass !== saved.bypass ||
      next.fetchTags !== saved.fetchTags);
  const addDomains = (value: string) => {
    if (!settings) return;
    setSettings({
      ...settings,
      bypass: domains([...hosts, value].join(",")).join(","),
    });
    setDraft("");
    setError("");
  };
  return (
    <Dialog label="网络设置" dismissible={!busy} onClose={onClose}>
      <form
        className="modal network-settings"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!settings || busy) return;
          setBusy(true);
          setError("");
          try {
            await api.saveNetworkSettings(next);
            onClose();
          } catch (e) {
            setError(errorText(e));
          } finally {
            setBusy(false);
          }
        }}
      >
        <header className="network-settings-heading">
          <span className="network-settings-mark">
            <Network size={23} aria-hidden="true" />
          </span>
          <div>
            <h2>网络设置</h2>
          </div>
          <IconButton
            label="关闭网络设置"
            icon={X}
            disabled={busy}
            onClick={onClose}
          />
        </header>
        <div className="network-settings-body">
          {settings ? (
            <>
              <section
                className="network-card"
                aria-labelledby="tags-section-title"
              >
                <div className="network-card-heading">
                  <span className="network-card-icon">
                    <Tags size={17} aria-hidden="true" />
                  </span>
                  <div>
                    <h3 id="tags-section-title">远端标签</h3>
                    <p>抓取和同步时自动获取远端标签</p>
                  </div>
                </div>
                <label className="network-tags-option">
                  <input
                    type="checkbox"
                    checked={settings.fetchTags}
                    disabled={busy}
                    onChange={(e) => {
                      setSettings({ ...settings, fetchTags: e.target.checked });
                      setError("");
                    }}
                  />
                  <span>获取远端标签</span>
                </label>
              </section>
              <div className="network-mode" role="group" aria-label="连接方式">
                <button
                  type="button"
                  aria-pressed={!manual}
                  disabled={busy}
                  onClick={() => {
                    setManual(false);
                    setError("");
                  }}
                >
                  <Globe2 size={17} aria-hidden="true" />
                  <span>
                    <strong>沿用 Git 配置</strong>
                    <small>使用已有的网络配置</small>
                  </span>
                  {!manual && <Check size={15} aria-hidden="true" />}
                </button>
                <button
                  type="button"
                  aria-pressed={manual}
                  disabled={busy}
                  onClick={() => {
                    setManual(true);
                    setError("");
                  }}
                >
                  <Route size={17} aria-hidden="true" />
                  <span>
                    <strong>手动代理</strong>
                    <small>代理与直连分别设置</small>
                  </span>
                  {manual && <Check size={15} aria-hidden="true" />}
                </button>
              </div>
              <section
                className={"network-card" + (!manual ? " is-inactive" : "")}
                aria-labelledby="proxy-section-title"
              >
                <div className="network-card-heading">
                  <span className="network-card-icon">
                    <Globe2 size={17} aria-hidden="true" />
                  </span>
                  <div>
                    <h3 id="proxy-section-title">代理连接</h3>
                  </div>
                  <span className="network-card-tag">
                    {manual ? "手动配置" : "沿用配置"}
                  </span>
                </div>
                <label className="network-field-label" htmlFor="network-proxy">
                  代理地址
                </label>
                <div className="network-proxy-input">
                  <Route size={16} aria-hidden="true" />
                  <input
                    id="network-proxy"
                    disabled={busy || !manual}
                    required={manual}
                    value={settings.proxy}
                    placeholder="http://127.0.0.1:12345"
                    spellCheck={false}
                    aria-describedby={manual ? "network-proxy-help" : undefined}
                    onChange={(e) => {
                      setSettings({ ...settings, proxy: e.target.value });
                      setError("");
                    }}
                  />
                </div>
                {manual && (
                  <p className="network-field-help" id="network-proxy-help">
                    支持 HTTP / HTTPS / SOCKS5
                  </p>
                )}
              </section>
              <section
                className={"network-card" + (!manual ? " is-inactive" : "")}
                aria-labelledby="bypass-section-title"
              >
                <div className="network-card-heading">
                  <span className="network-card-icon direct">
                    <ArrowRight size={17} aria-hidden="true" />
                  </span>
                  <div>
                    <h3 id="bypass-section-title">直连规则</h3>
                    <p>这些域名绕过上方代理，直接连接</p>
                  </div>
                  <span className="network-card-tag">
                    {hosts.length} 条规则
                  </span>
                </div>
                <div
                  className="network-domain-list"
                  aria-label="已添加的直连域名"
                >
                  {hosts.length ? (
                    hosts.map((host) => (
                      <span className="network-domain-chip" key={host}>
                        <span>{host}</span>
                        <IconButton
                          label={"移除直连域名 " + host}
                          icon={X}
                          disabled={busy || !manual}
                          onClick={() => {
                            setSettings({
                              ...settings,
                              bypass: hosts.filter((h) => h !== host).join(","),
                            });
                            setError("");
                          }}
                        />
                      </span>
                    ))
                  ) : (
                    <span className="network-domain-empty">
                      尚未添加直连域名
                    </span>
                  )}
                </div>
                <div className="network-domain-input">
                  <input
                    aria-label="直连域名"
                    disabled={busy || !manual}
                    value={draft}
                    placeholder="输入域名，按 Enter 添加"
                    spellCheck={false}
                    aria-describedby="network-bypass-help"
                    onChange={(e) => setDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                        e.preventDefault();
                        addDomains(draft);
                      }
                    }}
                  />
                  <IconButton
                    label="添加直连域名"
                    icon={Plus}
                    disabled={busy || !manual || !draft.trim()}
                    onClick={() => addDomains(draft)}
                  />
                </div>
                <div className="network-domain-hints">
                  <p className="network-field-help" id="network-bypass-help">
                    逗号或空格分隔多个域名
                  </p>
                  {!hosts.includes(".devops.aliyuncs.com") && (
                    <button
                      className="network-domain-preset"
                      type="button"
                      disabled={busy || !manual}
                      onClick={() =>
                        addDomains([draft, ".devops.aliyuncs.com"].join(","))
                      }
                    >
                      <Plus size={12} aria-hidden="true" />
                      Codeup 直连
                    </button>
                  )}
                </div>
              </section>
            </>
          ) : (
            !error && (
              <div className="network-settings-loading">
                <LoaderCircle size={20} className="spin" aria-hidden="true" />
                正在读取网络设置…
              </div>
            )
          )}
          {error && (
            <div className="network-settings-error" role="alert">
              <Info size={16} aria-hidden="true" />
              <span>{error}</span>
              {!settings && (
                <button type="button" onClick={() => setRetry((n) => n + 1)}>
                  <RefreshCw size={14} aria-hidden="true" />
                  重试
                </button>
              )}
            </div>
          )}
        </div>
        <footer className="network-settings-footer">
          <span className="network-save-note">
            <ShieldCheck size={14} aria-hidden="true" />
            {dirty ? "有未保存的更改" : "仅保存在本机"}
          </span>
          <div>
            <button type="button" disabled={busy} onClick={onClose}>
              取消
            </button>
            <button className="primary" disabled={!settings || busy}>
              {busy ? (
                <LoaderCircle size={15} className="spin" aria-hidden="true" />
              ) : (
                <Check size={15} aria-hidden="true" />
              )}
              {busy ? "保存中…" : "保存"}
            </button>
          </div>
        </footer>
      </form>
    </Dialog>
  );
}
