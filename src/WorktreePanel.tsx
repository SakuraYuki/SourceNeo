import { useState } from "react";
import {
  Check,
  Copy,
  FileCode2,
  FolderTree,
  GitBranch,
  Lock,
  RefreshCw,
  Terminal,
  Trash2,
} from "lucide-react";
import { api } from "./api";
import { IconButton } from "./IconButton";
import { PopConfirm } from "./PopConfirm";
import { errorKind, errorText, type Worktree } from "./types";

function folderName(path: string) {
  const cleaned = path.replace(/[\\/]+$/, "");
  return cleaned.split(/[\\/]/).at(-1) || path;
}

interface DeleteState {
  worktree: Worktree;
  origin: HTMLElement;
  force: boolean;
  reasonKind: "dirty" | "locked" | null;
  error: string;
}

export function WorktreePanel({
  repoPath,
  worktrees,
  loading,
  error,
  onRefresh,
  onChanged,
  onOpenTool,
  onNotice,
}: {
  repoPath: string;
  worktrees: Worktree[];
  loading: boolean;
  error: string;
  onRefresh: () => void;
  onChanged: () => void;
  onOpenTool?: (path: string, kind: "terminal" | "editor") => void;
  onNotice?: (message: string) => void;
}) {
  const [copiedPath, setCopiedPath] = useState("");
  const [deleting, setDeleting] = useState<DeleteState | null>(null);
  const [busy, setBusy] = useState(false);

  async function confirmDelete(state: DeleteState) {
    if (busy) return;
    setBusy(true);
    setDeleting((old) => (old ? { ...old, error: "" } : null));
    try {
      await api.removeWorktree(repoPath, state.worktree.path, state.force);
      setDeleting(null);
      onChanged();
    } catch (e) {
      const kind = errorKind(e);
      const canForce = kind === "dirty" || kind === "locked";
      setDeleting((old) =>
        old
          ? {
              ...old,
              force: old.force || canForce,
              reasonKind: canForce ? kind : old.reasonKind,
              error: errorText(e),
            }
          : null,
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="subpanel worktree-panel">
      <div className="subpanel-toolbar">
        <span className="muted">
          {worktrees.length ? `共 ${worktrees.length} 个工作树` : "工作树"}
        </span>
        <IconButton
          label="刷新 Worktree"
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
      ) : loading && !worktrees.length ? (
        <div className="history-empty">
          <FolderTree size={28} />
          <p>正在读取 Worktree…</p>
        </div>
      ) : !worktrees.length ? (
        <div className="history-empty">
          <FolderTree size={28} />
          <p>暂无 Worktree</p>
        </div>
      ) : (
        <div className="worktree-list" role="list" aria-label="Worktree 列表">
          {worktrees.map((wt) => {
            const name = folderName(wt.path);
            const canDelete = !wt.main && !wt.current;
            return (
              <div className="worktree-item" role="listitem" key={wt.path}>
                <div className="worktree-info">
                  <div className="worktree-title-row">
                    <strong className="ellipsis" title={wt.path}>
                      {name}
                    </strong>
                    {wt.main && (
                      <span className="pill-tag accent-tag">主工作树</span>
                    )}
                    {wt.current && (
                      <span className="pill-tag success-tag">当前</span>
                    )}
                    {wt.locked && (
                      <span
                        className="pill-tag warning-tag"
                        title={wt.lockReason ?? "已锁定"}
                      >
                        <Lock size={10} aria-hidden="true" />
                        已锁定
                      </span>
                    )}
                    {wt.prunable && (
                      <span
                        className="pill-tag error-tag"
                        title={wt.pruneReason ?? "目录不存在或已失效"}
                      >
                        目录已失效
                      </span>
                    )}
                    {wt.bare && <span className="pill-tag">Bare</span>}
                  </div>
                  <div className="worktree-meta">
                    <span className="worktree-branch">
                      <GitBranch size={12} aria-hidden="true" />
                      <span>
                        {wt.detached ? "游离 HEAD" : (wt.branch ?? "(无分支)")}
                      </span>
                      {wt.head && <code>{wt.head.slice(0, 7)}</code>}
                    </span>
                    <span className="worktree-path ellipsis" title={wt.path}>
                      {wt.path}
                    </span>
                  </div>
                </div>
                <div className="worktree-actions">
                  <IconButton
                    label={`复制路径 ${name}`}
                    icon={copiedPath === wt.path ? Check : Copy}
                    onClick={() => {
                      void api
                        .copy(wt.path)
                        .then(() => {
                          setCopiedPath(wt.path);
                          onNotice?.("已复制路径");
                        })
                        .catch((e) => onNotice?.(errorText(e)));
                    }}
                  />
                  {onOpenTool && (
                    <>
                      <IconButton
                        label={`在终端打开 ${name}`}
                        icon={Terminal}
                        disabled={wt.prunable}
                        onClick={() => onOpenTool(wt.path, "terminal")}
                      />
                      <IconButton
                        label={`在编辑器打开 ${name}`}
                        icon={FileCode2}
                        disabled={wt.prunable}
                        onClick={() => onOpenTool(wt.path, "editor")}
                      />
                    </>
                  )}
                  {canDelete && (
                    <IconButton
                      className="danger-icon"
                      label={`删除 Worktree ${name}`}
                      icon={Trash2}
                      disabled={busy}
                      aria-haspopup="dialog"
                      onClick={(event) => {
                        setDeleting({
                          worktree: wt,
                          origin: event.currentTarget,
                          force: false,
                          reasonKind: null,
                          error: "",
                        });
                      }}
                    />
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
      {deleting && (
        <PopConfirm
          origin={deleting.origin}
          label="删除 Worktree 确认"
          title={
            deleting.force
              ? `强制删除 ${folderName(deleting.worktree.path)}？`
              : `删除 ${folderName(deleting.worktree.path)}？`
          }
          description={
            deleting.force
              ? deleting.reasonKind === "locked"
                ? "该 Worktree 已锁定，强制删除将解锁并移除该目录。"
                : "该 Worktree 存在未提交改动，强制删除将丢弃这些改动。"
              : "将移除该 Worktree 目录及其工作树记录。"
          }
          confirmText={deleting.force ? "强制删除" : "删除"}
          busy={busy}
          error={deleting.error}
          onClose={() => {
            if (!busy) setDeleting(null);
          }}
          onConfirm={() => void confirmDelete(deleting)}
        />
      )}
    </div>
  );
}
