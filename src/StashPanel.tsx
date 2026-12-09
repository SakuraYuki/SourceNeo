import { useEffect, useState } from "react";
import { Archive, GitBranch, RefreshCw, Trash2, X } from "lucide-react";
import { api } from "./api";
import { IconButton } from "./IconButton";
import { PopConfirm } from "./PopConfirm";
import { errorText, type ChangedFile, type StashEntry } from "./types";

function formatDate(value: string) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return value;
  const pad = (part: number) => String(part).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function StashInspector({
  repoPath,
  entry,
  onClose,
}: {
  repoPath: string;
  entry: StashEntry;
  onClose: () => void;
}) {
  const [files, setFiles] = useState<ChangedFile[]>([]);
  const [file, setFile] = useState("");
  const [patch, setPatch] = useState("");
  const [loading, setLoading] = useState(true);
  const [diffLoading, setDiffLoading] = useState(false);
  const [error, setError] = useState("");
  const [diffError, setDiffError] = useState("");
  const [reload, setReload] = useState(0);
  const [diffReload, setDiffReload] = useState(0);

  useEffect(() => {
    let cancelled = false;
    setFiles([]);
    setFile("");
    setError("");
    setLoading(true);
    void api
      .stashChanges(repoPath, entry.reference)
      .then((list) => {
        if (cancelled) return;
        setFiles(list);
        setFile(list[0]?.path ?? "");
      })
      .catch((e) => {
        if (!cancelled) setError(errorText(e));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [repoPath, entry.reference, entry.hash, reload]);

  useEffect(() => {
    let cancelled = false;
    setPatch("");
    setDiffError("");
    setDiffLoading(Boolean(file));
    if (file) {
      void api
        .stashDiff(repoPath, entry.reference, file)
        .then((value) => {
          if (!cancelled) setPatch(value);
        })
        .catch((e) => {
          if (!cancelled) setDiffError(errorText(e));
        })
        .finally(() => {
          if (!cancelled) setDiffLoading(false);
        });
    }
    return () => {
      cancelled = true;
    };
  }, [repoPath, entry.reference, entry.hash, file, diffReload]);

  const lines = patch.split("\n");
  return (
    <section className="commit-inspector" aria-label="Stash 变更详情">
      <div className="inspector-heading">
        <strong title={entry.message}>
          {entry.reference} · {entry.message || "无说明"}
        </strong>
        <button
          className="icon-btn"
          aria-label="收起 Stash 详情"
          onClick={onClose}
        >
          <X size={14} />
        </button>
      </div>
      <div className="comparison-note">
        {loading
          ? "正在读取变更文件…"
          : `${files.length} 个变更文件${entry.branch ? ` · ${entry.branch}` : ""} · ${entry.hash.slice(0, 7)}`}
      </div>
      {loading ? (
        <p className="inspector-message">正在读取变更文件…</p>
      ) : error ? (
        <div className="inspector-message">
          <p role="alert" className="error-text">
            {error}
          </p>
          <button onClick={() => setReload((n) => n + 1)}>重试文件列表</button>
        </div>
      ) : !files.length ? (
        <p className="inspector-message">此储藏没有文件变更</p>
      ) : (
        <div className="commit-files-layout">
          <div className="changed-files" role="list" aria-label="变更文件">
            {files.map((item) => (
              <button
                key={item.path}
                aria-label={`${item.status[0]} ${item.oldPath ? `${item.oldPath} → ` : ""}${item.path}`}
                aria-pressed={file === item.path}
                onClick={() => setFile(item.path)}
                title={
                  item.oldPath ? `${item.oldPath} → ${item.path}` : item.path
                }
              >
                <span className={`file-status status-${item.status[0]}`}>
                  {item.status[0]}
                </span>
                <span>
                  {item.oldPath && <small>{item.oldPath} → </small>}
                  {item.path}
                </span>
              </button>
            ))}
          </div>
          <div
            className="file-patch"
            aria-label="文件差异"
            aria-busy={diffLoading}
          >
            {diffLoading ? (
              <p className="inspector-message">正在读取 diff…</p>
            ) : diffError ? (
              <div className="inspector-message">
                <p role="alert" className="error-text">
                  {diffError}
                </p>
                <button onClick={() => setDiffReload((n) => n + 1)}>
                  重试 diff
                </button>
              </div>
            ) : (
              <>
                {lines.length > 2000 && (
                  <p className="comparison-note">仅预览前 2,000 行</p>
                )}
                <pre>
                  {patch
                    ? lines.slice(0, 2000).map((line, i) => (
                        <span
                          key={i}
                          className={
                            line.startsWith("+")
                              ? "diff-add"
                              : line.startsWith("-")
                                ? "diff-delete"
                                : line.startsWith("@@")
                                  ? "diff-hunk"
                                  : ""
                          }
                        >
                          {line || " "}
                        </span>
                      ))
                    : "无文本差异"}
                </pre>
              </>
            )}
          </div>
        </div>
      )}
    </section>
  );
}

export function StashPanel({
  repoPath,
  stashes,
  loading,
  error,
  onRefresh,
  onChanged,
}: {
  repoPath: string;
  stashes: StashEntry[];
  loading: boolean;
  error: string;
  onRefresh: () => void;
  onChanged: () => void;
}) {
  const [selected, setSelected] = useState<StashEntry | null>(null);
  const [deleting, setDeleting] = useState<{
    entry: StashEntry;
    origin: HTMLElement;
    error: string;
  } | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setSelected((old) =>
      old
        ? (stashes.find(
            (item) =>
              item.hash === old.hash && item.reference === old.reference,
          ) ?? null)
        : null,
    );
  }, [stashes]);

  async function confirmDrop() {
    if (!deleting || busy) return;
    setBusy(true);
    setDeleting((old) => (old ? { ...old, error: "" } : null));
    try {
      await api.dropStash(
        repoPath,
        deleting.entry.reference,
        deleting.entry.hash,
      );
      if (selected?.hash === deleting.entry.hash) setSelected(null);
      setDeleting(null);
      onChanged();
    } catch (e) {
      setDeleting((old) => (old ? { ...old, error: errorText(e) } : null));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="subpanel stash-panel">
      <div className="subpanel-toolbar">
        <span className="muted">
          {stashes.length ? `共 ${stashes.length} 条储藏` : "储藏列表"}
        </span>
        <IconButton
          label="刷新 Stash"
          icon={RefreshCw}
          disabled={loading || !repoPath}
          onClick={onRefresh}
        />
      </div>
      {error ? (
        <div className="history-empty">
          <p role="alert" className="error-text">
            {error}
          </p>
          <button onClick={onRefresh}>重试</button>
        </div>
      ) : loading && !stashes.length ? (
        <div className="history-empty">
          <Archive size={28} />
          <p>正在读取 Stash…</p>
        </div>
      ) : !stashes.length ? (
        <div className="history-empty">
          <Archive size={28} />
          <p>暂无 Stash</p>
        </div>
      ) : (
        <div className="stash-list" role="list" aria-label="Stash 列表">
          {stashes.map((entry) => {
            const isSelected =
              selected?.hash === entry.hash &&
              selected?.reference === entry.reference;
            return (
              <div
                key={`${entry.reference}:${entry.hash}`}
                role="listitem"
                className={`stash-row ${isSelected ? "selected" : ""}`}
              >
                <button
                  className="stash-select"
                  aria-pressed={isSelected}
                  onClick={() => setSelected(isSelected ? null : entry)}
                  title={`${entry.reference} · ${entry.hash}\n${entry.message}`}
                >
                  <code className="stash-ref">{entry.reference}</code>
                  {entry.branch && (
                    <span className="ref">
                      <GitBranch size={10} aria-hidden="true" />
                      {entry.branch}
                    </span>
                  )}
                  <span className="stash-message ellipsis">
                    {entry.message || "（无说明）"}
                  </span>
                  <code className="stash-hash">{entry.hash.slice(0, 7)}</code>
                  <time className="muted mono stash-date" dateTime={entry.date}>
                    {formatDate(entry.date)}
                  </time>
                </button>
                <IconButton
                  className="stash-delete-btn danger-icon"
                  label={`删除 ${entry.reference}`}
                  icon={Trash2}
                  disabled={busy}
                  aria-haspopup="dialog"
                  onClick={(event) => {
                    setDeleting({
                      entry,
                      origin: event.currentTarget,
                      error: "",
                    });
                  }}
                />
              </div>
            );
          })}
        </div>
      )}
      {selected && (
        <StashInspector
          key={`${repoPath}:${selected.reference}:${selected.hash}`}
          repoPath={repoPath}
          entry={selected}
          onClose={() => setSelected(null)}
        />
      )}
      {deleting && (
        <PopConfirm
          origin={deleting.origin}
          label="删除 Stash 确认"
          title={`删除 ${deleting.entry.reference}？`}
          description="删除后无法恢复该储藏内容。"
          confirmText="删除"
          busy={busy}
          error={deleting.error}
          onClose={() => {
            if (!busy) setDeleting(null);
          }}
          onConfirm={() => void confirmDrop()}
        />
      )}
    </div>
  );
}
