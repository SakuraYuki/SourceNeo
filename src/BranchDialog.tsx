import { useEffect, useRef, useState } from "react";
import { GitBranch, RefreshCw, Trash2, X } from "lucide-react";
import { IconButton } from "./IconButton";
import { api } from "./api";
import { Dialog } from "./Dialog";
import { PopConfirm } from "./PopConfirm";
import { errorKind, errorText, type Branch, type Repo } from "./types";

interface DeleteState {
  branch: Branch;
  origin: HTMLElement;
  force: boolean;
  error: string;
}

export function BranchDialog({
  repo,
  onClose,
  onSwitch,
  onDeleted,
}: {
  repo: Repo;
  onClose: () => void;
  onSwitch: (reference: string, create: boolean) => Promise<void>;
  onDeleted?: () => void | Promise<void>;
}) {
  const [branches, setBranches] = useState<Branch[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [name, setName] = useState("");
  const [reload, setReload] = useState(0);
  const [deleting, setDeleting] = useState<DeleteState | null>(null);
  const active = useRef(true);
  const guard = useRef(false);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    void api
      .branches(repo.path)
      .then((result) => {
        if (!cancelled) setBranches(result);
      })
      .catch((e) => {
        if (!cancelled)
          setError((previous) =>
            previous
              ? `${previous}\n分支列表读取失败：${errorText(e)}`
              : errorText(e),
          );
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [repo.path, reload]);

  async function choose(reference: string, create = false) {
    if (guard.current) return;
    guard.current = true;
    setPending(true);
    setError("");
    setDeleting(null);
    try {
      await onSwitch(reference, create);
      if (active.current) onClose();
    } catch (e) {
      if (active.current) {
        setError(errorText(e));
        setReload((n) => n + 1);
      }
    } finally {
      guard.current = false;
      if (active.current) setPending(false);
    }
  }

  async function confirmDelete(state: DeleteState) {
    if (guard.current) return;
    guard.current = true;
    setPending(true);
    setDeleting((old) => (old ? { ...old, error: "" } : null));
    try {
      await api.deleteBranch(repo.path, state.branch.name, state.force);
      if (active.current) {
        setDeleting(null);
        setReload((n) => n + 1);
        void onDeleted?.();
      }
    } catch (e) {
      if (active.current) {
        const kind = errorKind(e);
        setDeleting((old) =>
          old
            ? {
                ...old,
                force: old.force || kind === "unmerged",
                error: errorText(e),
              }
            : null,
        );
      }
    } finally {
      guard.current = false;
      if (active.current) setPending(false);
    }
  }

  return (
    <Dialog label="切换分支" onClose={onClose}>
      <div className="modal branch-modal" onClick={(e) => e.stopPropagation()}>
        <div className="inspector-heading">
          <h2>切换分支 · {repo.name}</h2>
          <button
            className="icon-btn"
            aria-label="关闭分支窗口"
            onClick={onClose}
          >
            <X size={16} />
          </button>
        </div>
        {error && (
          <p role="alert" className="error-text">
            {error}
          </p>
        )}
        {loading ? (
          <p className="muted">正在读取分支…</p>
        ) : (
          <>
            <div className="branch-list">
              {[false, true].map((remote) => {
                const list = branches.filter((b) => b.remote === remote);
                return (
                  <section key={String(remote)}>
                    <h3>{remote ? "远程分支" : "本地分支"}</h3>
                    {list.map((b) => (
                      <div className="branch-row" key={b.reference}>
                        <button
                          className="branch-item-btn"
                          aria-label={`${b.name} ${b.current ? "当前" : remote ? "创建并切换" : "切换"}`}
                          disabled={pending || b.current}
                          onClick={() => void choose(b.reference)}
                          title={b.name}
                        >
                          <GitBranch size={14} />
                          <span className="ellipsis">{b.name}</span>
                          <small>
                            {b.current
                              ? "当前"
                              : remote
                                ? "创建并切换"
                                : "切换"}
                          </small>
                        </button>
                        {!remote && !b.current && (
                          <IconButton
                            className="branch-delete-btn danger-icon"
                            label={`删除本地分支 ${b.name}`}
                            icon={Trash2}
                            disabled={pending}
                            aria-haspopup="dialog"
                            onClick={(event) => {
                              setError("");
                              setDeleting({
                                branch: b,
                                origin: event.currentTarget,
                                force: false,
                                error: "",
                              });
                            }}
                          />
                        )}
                      </div>
                    ))}
                    {!list.length && (
                      <p className="branch-empty">
                        暂无{remote ? "远程" : "本地"}分支
                      </p>
                    )}
                  </section>
                );
              })}
            </div>
            <form
              className="new-branch"
              onSubmit={(e) => {
                e.preventDefault();
                void choose(name, true);
              }}
            >
              <label htmlFor="new-branch-name">从当前 HEAD 新建分支</label>
              <div>
                <input
                  id="new-branch-name"
                  value={name}
                  disabled={pending}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="feature/new-branch"
                />
                <button disabled={pending || !name}>新建并切换</button>
              </div>
            </form>
          </>
        )}
        <div className="modal-actions">
          <IconButton
            label="重新加载"
            icon={RefreshCw}
            disabled={pending || loading}
            onClick={() => {
              setError("");
              setReload((n) => n + 1);
            }}
          />
          <button onClick={onClose}>关闭</button>
        </div>
        {deleting && (
          <PopConfirm
            origin={deleting.origin}
            label="删除本地分支确认"
            title={
              deleting.force
                ? `强制删除 ${deleting.branch.name}？`
                : `删除分支 ${deleting.branch.name}？`
            }
            description={
              deleting.force
                ? "该分支有未合并提交，强制删除后难以恢复。"
                : "将删除该本地分支。"
            }
            confirmText={deleting.force ? "强制删除" : "删除"}
            busy={pending}
            error={deleting.error}
            onClose={() => {
              if (!pending) setDeleting(null);
            }}
            onConfirm={() => void confirmDelete(deleting)}
          />
        )}
      </div>
    </Dialog>
  );
}
