import { createPortal } from "react-dom";
import { AcquireDialog } from "./AcquireDialog";
import { SyncPreviewDialog } from "./SyncPreviewDialog";
import { CompareDialog } from "./CompareDialog";
import { OperationLogs } from "./OperationLogs";
import { WorktreePanel } from "./WorktreePanel";
import { StashPanel } from "./StashPanel";
import { IconButton } from "./IconButton";
import { PopConfirm } from "./PopConfirm";
import { useRepositoryStatus } from "./hooks/useRepositoryStatus";
import { useRepositoryHistory } from "./hooks/useRepositoryHistory";
import { useBatchOperations } from "./hooks/useBatchOperations";
import { useOperationProgress } from "./hooks/useOperationProgress";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  Activity,
  Archive,
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  FolderGit2,
  FolderTree,
  GitBranch,
  GitFork,
  GitMerge,
  History as HistoryIcon,
  LoaderCircle,
  Monitor,
  Plus,
  RefreshCw,
  Search,
  Settings2,
  MoreHorizontal,
  X,
  Terminal,
  Sun,
  Moon,
  Columns2,
  Rows2,
  CloudDownload,
  Pin,
  PinOff,
  LockKeyhole,
  LockKeyholeOpen,
  FolderInput,
  FolderOpen,
  GitCompareArrows,
  GitPullRequestArrow,
  ClipboardCopy,
  Copy,
  FileCode2,
  FileSearch,
  FolderMinus,
  ListX,
  ScanSearch,
} from "lucide-react";
import { api, desktop, pooled } from "./api";
import {
  errorText,
  type LogEntry,
  type Repo,
  type RepoFlagsPatch,
  type RepoStatus,
  type RepoGroup,
  type GroupEdit,
  type Worktree,
  type StashEntry,
} from "./types";
import { RepoCheckbox, RepoGroupsDialog, MoveReposDialog } from "./RepoGroups";
import { BatchReport, type BatchResult } from "./BatchReport";
import { HistoryView } from "./HistoryView";
import { Dialog } from "./Dialog";
import { BranchDialog } from "./BranchDialog";
import { AttentionDialog } from "./AttentionDialog";
import { ToolSettingsDialog } from "./ExternalTools";
import { NetworkSettingsDialog } from "./NetworkSettings";
import { RepoMenu, type MenuAction } from "./RepoMenu";
import { attention } from "./attention";
import {
  applyTheme,
  initialTheme,
  initialLayout,
  initialPanelWidth,
  MIN_PANEL_WIDTH,
  MAX_PANEL_WIDTH,
  savePreference,
  type Theme,
  type Layout,
} from "./preferences";
const REPO_ROW_HEIGHT = 30;
const emptyHistory: import("./types").History = {
  commits: [],
  hasMore: false,
  shallow: false,
};
function time(t: number | null | undefined) {
  if (!t) return "尚未获取";
  const date = new Date(t * 1000);
  const clock = date.toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
  });
  return date.toDateString() === new Date().toDateString()
    ? clock
    : `${date.getMonth() + 1}/${date.getDate()} ${clock}`;
}
function StatusIcon({ kind }: { kind: RepoStatus["kind"] }) {
  if (kind === "synced") return <Check size={13} />;
  if (kind === "ahead") return <ArrowUp size={13} />;
  if (kind === "behind") return <ArrowDown size={13} />;
  if (kind === "diverged") return <GitFork size={13} />;
  if (kind === "conflict") return <GitMerge size={13} />;
  return <CircleAlert size={13} />;
}
export default function App() {
  const [theme, setTheme] = useState<Theme>(initialTheme);
  const [layout, setLayout] = useState<Layout>(initialLayout);
  const [panelWidth, setPanelWidth] = useState(initialPanelWidth);
  const [viewportWidth, setViewportWidth] = useState(window.innerWidth);
  const isSide = layout === "side" && viewportWidth >= 1040;
  const maximumPanelWidth = Math.max(
    MIN_PANEL_WIDTH,
    Math.min(MAX_PANEL_WIDTH, viewportWidth - 610),
  );
  const effectivePanelWidth = Math.min(panelWidth, maximumPanelWidth);
  useEffect(() => {
    applyTheme(theme);
    savePreference("theme", theme);
    void api
      .theme(theme)
      .catch((e) => setNotice(`窗口主题切换失败：${errorText(e)}`));
    if (theme !== "system" || typeof window.matchMedia !== "function") return;
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => applyTheme("system");
    media.addEventListener?.("change", onChange);
    return () => media.removeEventListener?.("change", onChange);
  }, [theme]);
  useEffect(() => {
    savePreference("layout", layout);
  }, [layout]);
  useEffect(() => {
    savePreference("panelWidth", String(panelWidth));
  }, [panelWidth]);
  const [repos, setRepos] = useState<Repo[]>([]);
  const [groups, setGroups] = useState<RepoGroup[]>([]);
  const [groupsOpen, setGroupsOpen] = useState(false);
  const [movePaths, setMovePaths] = useState<string[] | null>(null);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const checkAnchor = useRef<{ path: string; section: string } | null>(null);
  const flagsSaving = useRef(new Set<string>());
  const flagsRevision = useRef(0);
  const savedFlags = useRef(
    new Map<string, { revision: number; flags: RepoFlagsPatch }>(),
  );
  const [flagsBusy, setFlagsBusy] = useState<Set<string>>(new Set());
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const groupGuard = useRef(false);
  const groupRevision = useRef(0);
  const [selected, setSelected] = useState("");
  const [busy, setBusy] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState(false);
  const [tab, setTab] = useState<"history" | "worktrees" | "stashes" | "logs">(
    "history",
  );
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [allBranches, setAllBranches] = useState(false);
  const [focusSearchToken, setFocusSearchToken] = useState(0);
  const [worktrees, setWorktrees] = useState<Worktree[]>([]);
  const [worktreesLoading, setWorktreesLoading] = useState(false);
  const [worktreesError, setWorktreesError] = useState("");
  const worktreesRequest = useRef(0);
  const [stashes, setStashes] = useState<StashEntry[]>([]);
  const [stashesLoading, setStashesLoading] = useState(false);
  const [stashesError, setStashesError] = useState("");
  const stashesRequest = useRef(0);
  const [dragState, setDragState] = useState<{
    paths: string[];
    label: string;
    x: number;
    y: number;
    targetKey: string | null;
  } | null>(null);
  const suppressRepoClick = useRef(false);
  const [notice, setNotice] = useState("");
  const [acquire, setAcquire] = useState<"clone" | "scan" | null>(null);
  const [previewRepo, setPreviewRepo] = useState<Repo | null>(null);
  const [compareRepo, setCompareRepo] = useState<Repo | null>(null);
  const [adding, setAdding] = useState(false);
  const [branchRepo, setBranchRepo] = useState<Repo | null>(null);
  const [branchRevision, setBranchRevision] = useState(0);
  const [menu, setMenu] = useState<{
    repo: Repo;
    x: number;
    y: number;
    origin: HTMLElement;
  } | null>(null);
  const [toolsOpen, setToolsOpen] = useState(false);
  const [networkOpen, setNetworkOpen] = useState(false);
  const toolBusy = useRef(new Set<string>());
  const [openingTools, setOpeningTools] = useState<Set<string>>(new Set());
  const remoteRequest = useRef(0);
  const [fetchChoice, setFetchChoice] = useState<{
    repo: Repo;
    remotes: string[];
  } | null>(null);
  const [issuesOpen, setIssuesOpen] = useState(false);
  const [issuesPath, setIssuesPath] = useState<string | undefined>();
  const [addError, setAddError] = useState("");
  const [addSubmitting, setAddSubmitting] = useState(false);
  const addSession = useRef(0);
  const pendingAdd = useRef<number | null>(null);
  function closeAdd() {
    addSession.current++;
    pendingAdd.current = null;
    setAddSubmitting(false);
    setAdding(false);
  }
  const [pathInput, setPathInput] = useState("");
  const [remove, setRemove] = useState<Repo | null>(null);
  const [removeOrigin, setRemoveOrigin] = useState<HTMLElement | null>(null);
  const [removeError, setRemoveError] = useState("");
  const [removeSubmitting, setRemoveSubmitting] = useState(false);
  const removeSession = useRef(0);
  const pendingRemove = useRef<number | null>(null);
  function closeRemove() {
    removeSession.current++;
    pendingRemove.current = null;
    setRemoveSubmitting(false);
    setRemove(null);
  }
  const [panelHeight, setPanelHeight] = useState(244);
  const [viewportHeight, setViewportHeight] = useState(window.innerHeight);
  useEffect(() => {
    const resize = () => {
      setViewportHeight(window.innerHeight);
      setViewportWidth(window.innerWidth);
    };
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  const repoRef = useRef(repos);
  repoRef.current = repos;
  const busyRef = useRef(new Set<string>());
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const mounted = useRef(true);
  const {
    statuses,
    setStatuses,
    failures,
    setFailures,
    refreshing,
    readStatus,
    refresh,
  } = useRepositoryStatus(repoRef, busyRef, selectedRef, mounted);
  const statusFingerprint =
    selected && statuses[selected]
      ? `${statuses[selected].head}:${statuses[selected].branch}:${statuses[selected].ahead}:${statuses[selected].behind}`
      : "";
  const {
    history,
    historyLoading,
    historyError,
    limit,
    setLimit,
    loadHistory,
  } = useRepositoryHistory(selected, allBranches, statusFingerprint);
  const repoListRequest = useRef(0);
  const reloadRepos = useCallback(async () => {
    const id = ++repoListRequest.current;
    const revision = groupRevision.current;
    const flagsAtStart = flagsRevision.current;
    try {
      const [snapshot, savedGroups] = await Promise.all([
        api.list(),
        api.groups(),
      ]);
      if (!mounted.current || id !== repoListRequest.current) return null;
      // Keep membership from the list, but do not roll back marks saved while it loaded.
      const list = snapshot.map((r) => {
        const saved = savedFlags.current.get(r.path);
        return saved && saved.revision > flagsAtStart
          ? { ...r, ...saved.flags }
          : r;
      });
      repoRef.current = list;
      setRepos(list);
      if (revision === groupRevision.current) setGroups(savedGroups);
      setChecked(
        (old) =>
          new Set(list.filter((r) => old.has(r.path)).map((r) => r.path)),
      );
      setSelected((current) =>
        list.some((r) => r.path === current) ? current : (list[0]?.path ?? ""),
      );
      return list;
    } catch (e) {
      if (mounted.current && id === repoListRequest.current) throw e;
      return null;
    }
  }, []);
  async function editGroups(edit: GroupEdit) {
    if (groupGuard.current) throw new Error("分组正在保存，请稍后重试");
    groupGuard.current = true;
    groupRevision.current++;
    try {
      const next = await api.editGroups(edit);
      if (mounted.current) setGroups(next);
    } finally {
      groupRevision.current++;
      groupGuard.current = false;
    }
  }
  function toggleChecked(paths: string[]) {
    checkAnchor.current = null;
    setChecked((old) => {
      const next = new Set(old);
      const all = paths.every((p) => old.has(p));
      paths.forEach((p) => (all ? next.delete(p) : next.add(p)));
      return next;
    });
  }
  const refreshLogs = useCallback(async () => {
    try {
      setLogs(await api.logs());
    } catch (e) {
      setNotice(errorText(e));
    }
  }, []);
  const loadWorktrees = useCallback(async (path: string) => {
    const id = ++worktreesRequest.current;
    if (!path || !api.worktrees) {
      setWorktrees([]);
      setWorktreesError("");
      setWorktreesLoading(false);
      return;
    }
    setWorktreesLoading(true);
    setWorktreesError("");
    try {
      const list = await api.worktrees(path);
      if (mounted.current && id === worktreesRequest.current) {
        setWorktrees(Array.isArray(list) ? list : []);
      }
    } catch (e) {
      if (mounted.current && id === worktreesRequest.current) {
        setWorktreesError(errorText(e));
      }
    } finally {
      if (mounted.current && id === worktreesRequest.current) {
        setWorktreesLoading(false);
      }
    }
  }, []);
  const loadStashes = useCallback(async (path: string) => {
    const id = ++stashesRequest.current;
    if (!path || !api.stashes) {
      setStashes([]);
      setStashesError("");
      setStashesLoading(false);
      return;
    }
    setStashesLoading(true);
    setStashesError("");
    try {
      const list = await api.stashes(path);
      if (mounted.current && id === stashesRequest.current) {
        setStashes(Array.isArray(list) ? list : []);
      }
    } catch (e) {
      if (mounted.current && id === stashesRequest.current) {
        setStashesError(errorText(e));
      }
    } finally {
      if (mounted.current && id === stashesRequest.current) {
        setStashesLoading(false);
      }
    }
  }, []);
  useEffect(() => {
    setWorktrees([]);
    setWorktreesError("");
    setStashes([]);
    setStashesError("");
    if (selected) {
      void loadWorktrees(selected);
      void loadStashes(selected);
    } else {
      worktreesRequest.current++;
      stashesRequest.current++;
    }
  }, [selected, loadWorktrees, loadStashes]);
  useEffect(() => {
    mounted.current = true;
    void reloadRepos()
      .then((list) => {
        if (list) void refresh(true);
      })
      .catch((e) => setNotice(errorText(e)));
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") void refresh();
    }, 15000);
    const focus = () => {
      void refresh();
    };
    window.addEventListener("focus", focus);
    return () => {
      mounted.current = false;
      clearInterval(timer);
      window.removeEventListener("focus", focus);
    };
  }, [refresh, reloadRepos]);
  const runSync = useCallback(
    async (
      repo: Repo,
      fetchOnly = false,
      remote?: string,
      reserved = false,
    ): Promise<BatchResult> => {
      if (!reserved && busyRef.current.has(repo.path))
        return { repo, outcome: "skipped", message: "仓库正在操作" };
      if (!reserved) busyRef.current.add(repo.path);
      setBusy(new Set(busyRef.current));
      try {
        const current = repoRef.current.find((r) => r.path === repo.path);
        if (
          !fetchOnly &&
          (current?.syncDisabled || flagsSaving.current.has(repo.path))
        )
          return {
            repo,
            outcome: "skipped",
            message: current?.syncDisabled
              ? "已禁止同步，仍可抓取"
              : "仓库标记正在保存，请稍后重试",
          };
        const s = fetchOnly
          ? await api.fetch(repo.path, remote)
          : await api.sync(repo.path);
        setStatuses((old) => ({ ...old, [repo.path]: s }));
        if (fetchOnly) setBranchRevision((n) => n + 1);
        if (fetchOnly)
          await pooled(
            repoRef.current.filter(
              (r) => r.path !== repo.path && r.commonDir === repo.commonDir,
            ),
            readStatus,
          );
        setFailures((old) => {
          const next = { ...old };
          delete next[repo.path];
          return next;
        });
        return {
          repo,
          outcome:
            fetchOnly || s.kind === "synced"
              ? "success"
              : s.kind === "error"
                ? "error"
                : "attention",
          message: s.message,
        };
      } catch (e) {
        setNotice(`${repo.name}：${errorText(e)}`);
        await readStatus(repo);
        return { repo, outcome: "error", message: errorText(e) };
      } finally {
        busyRef.current.delete(repo.path);
        setBusy(new Set(busyRef.current));
        await refreshLogs();
        const historyTarget = repoRef.current.find(
          (r) => r.path === selectedRef.current,
        );
        if (
          historyTarget &&
          (historyTarget.path === repo.path ||
            (fetchOnly && historyTarget.commonDir === repo.commonDir))
        ) {
          setLimit(100);
          void loadHistory(historyTarget.path, 100);
        }
      }
    },
    [readStatus, refreshLogs, loadHistory],
  );
  async function chooseFetch(target: Repo) {
    const id = ++remoteRequest.current;
    try {
      const remotes = await api.remotes(target.path);
      if (
        !mounted.current ||
        id !== remoteRequest.current ||
        !repoRef.current.some((r) => r.path === target.path)
      )
        return;
      setFetchChoice({ repo: target, remotes });
    } catch (e) {
      if (mounted.current && id === remoteRequest.current)
        setNotice(errorText(e));
    }
  }
  const { batch, runBatch, stopBatch, retryFailed } = useBatchOperations(
    repoRef,
    busyRef,
    mounted,
    setBusy,
    runSync,
  );
  const progress = useOperationProgress(busy.size > 0);
  const maximumPanelHeight = Math.max(
    106,
    viewportHeight - 380 - (notice ? 60 : 0) - (!desktop ? 30 : 0),
  );
  async function changeBranch(
    target: Repo,
    reference: string,
    create: boolean,
  ) {
    if (busyRef.current.has(target.path))
      throw new Error("该仓库正在操作，请稍后重试");
    busyRef.current.add(target.path);
    setBusy(new Set(busyRef.current));
    try {
      const next = await api.switchBranch(target.path, reference, create);
      setStatuses((old) => ({ ...old, [target.path]: next }));
      setFailures((old) => {
        const copy = { ...old };
        delete copy[target.path];
        return copy;
      });
    } catch (e) {
      // A post-checkout hook can fail after Git has already switched HEAD.
      await readStatus(target);
      throw e;
    } finally {
      if (selectedRef.current === target.path) {
        setLimit(100);
        await loadHistory(target.path, 100);
      }
      await refreshLogs();
      busyRef.current.delete(target.path);
      setBusy(new Set(busyRef.current));
    }
  }
  async function addPath(
    path: string,
    fromDialog = false,
    session = addSession.current,
  ) {
    if (!path.trim() || (fromDialog && pendingAdd.current === session)) return;
    if (fromDialog) {
      pendingAdd.current = session;
      setAddSubmitting(true);
      setAddError("");
    }
    try {
      const repo = await api.add(path);
      const list = await reloadRepos();
      if (session === addSession.current) {
        if (list && repoRef.current.some((r) => r.path === repo.path))
          setSelected(repo.path);
        if (fromDialog) {
          closeAdd();
          setPathInput("");
        }
      }
      await readStatus(repo);
      await refreshLogs();
    } catch (e) {
      if (fromDialog) {
        if (session === addSession.current) setAddError(errorText(e));
      } else setNotice(errorText(e));
    } finally {
      if (fromDialog && session === addSession.current) {
        pendingAdd.current = null;
        setAddSubmitting(false);
      }
    }
  }
  async function removeRepo(target: Repo) {
    const session = removeSession.current;
    if (pendingRemove.current === session) return;
    pendingRemove.current = session;
    setRemoveSubmitting(true);
    setRemoveError("");
    try {
      await api.remove(target.path);
      await reloadRepos();
      if (session === removeSession.current) closeRemove();
    } catch (e) {
      if (session === removeSession.current) setRemoveError(errorText(e));
    } finally {
      if (session === removeSession.current) {
        pendingRemove.current = null;
        setRemoveSubmitting(false);
      }
    }
  }
  async function pick() {
    if (!desktop) {
      setNotice("浏览器预览模式，请在桌面端管理本地仓库。");
      return;
    }
    try {
      const session = addSession.current;
      const path = await api.pick();
      if (typeof path === "string") await addPath(path, false, session);
    } catch (e) {
      setNotice(errorText(e));
    }
  }
  async function copyDiagnostic(path = selected) {
    if (!path) return;
    try {
      let text: string;
      try {
        text = await api.diagnostic(path);
      } catch (e) {
        text = `SourceNeo 诊断\n仓库：${path}\n读取失败：${errorText(e)}`;
      }
      await api.copy(text);
      setNotice("已复制诊断给 AI");
    } catch (e) {
      setNotice(`复制失败：${errorText(e)}`);
    }
  }
  function openRepoMenu(
    target: Repo,
    origin: HTMLElement,
    x?: number,
    y?: number,
  ) {
    if (x === undefined && menu?.origin === origin) {
      setMenu(null);
      return;
    }
    remoteRequest.current++;
    const bounds = origin.getBoundingClientRect();
    setMenu({
      repo: target,
      origin,
      x: x ?? bounds.left,
      y: y ?? bounds.bottom + 4,
    });
  }
  async function openTool(target: Repo, kind: string) {
    if (toolBusy.current.has(target.path)) return;
    toolBusy.current.add(target.path);
    setOpeningTools(new Set(toolBusy.current));
    try {
      await api.openTool(target.path, kind);
    } catch (e) {
      if (mounted.current) setNotice(`${target.name}：${errorText(e)}`);
    } finally {
      toolBusy.current.delete(target.path);
      if (mounted.current) setOpeningTools(new Set(toolBusy.current));
    }
  }
  async function updateRepoFlags(target: Repo, patch: RepoFlagsPatch) {
    if (flagsSaving.current.has(target.path)) return;
    flagsSaving.current.add(target.path);
    setFlagsBusy(new Set(flagsSaving.current));
    try {
      const updated = await api.updateRepoFlags(target.path, patch);
      if (!mounted.current) return;
      savedFlags.current.set(updated.path, {
        revision: ++flagsRevision.current,
        flags: { pinned: updated.pinned, syncDisabled: updated.syncDisabled },
      });
      const next = repoRef.current.map((r) =>
        r.path === updated.path ? updated : r,
      );
      repoRef.current = next;
      setRepos(next);
    } catch (e) {
      if (mounted.current)
        setNotice(`${target.name}：保存仓库标记失败：${errorText(e)}`);
    } finally {
      flagsSaving.current.delete(target.path);
      if (mounted.current) setFlagsBusy(new Set(flagsSaving.current));
    }
  }
  function menuActions(target: Repo): MenuAction[] {
    target = repos.find((r) => r.path === target.path) ?? target;
    const operating = busy.has(target.path);
    return [
      {
        label: "抓取",
        icon: CloudDownload,
        disabled: operating,
        run: () => void runSync(target, true),
      },
      {
        label: "选择远端抓取…",
        icon: FolderOpen,
        disabled: operating,
        run: () => void chooseFetch(target),
      },
      {
        label: "同步",
        icon: RefreshCw,
        disabled:
          operating || target.syncDisabled || flagsBusy.has(target.path),
        run: () => void runSync(target),
      },
      {
        label: "同步预览…",
        icon: ScanSearch,
        disabled: operating,
        run: () => setPreviewRepo(target),
      },
      {
        label: "与上游比较…",
        icon: GitCompareArrows,
        run: () => setCompareRepo(target),
      },
      {
        label: "搜索提交",
        icon: Search,
        run: () => {
          setSelected(target.path);
          setTab("history");
          setFocusSearchToken((n) => n + 1);
        },
      },
      {
        label: "切换分支…",
        icon: GitBranch,
        disabled: operating,
        run: () => setBranchRepo(target),
      },
      {
        label: "查看详情",
        icon: FileSearch,
        run: () => {
          setIssuesPath(target.path);
          setIssuesOpen(true);
        },
      },
      {
        label: target.pinned ? "取消置顶" : "置顶仓库",
        icon: target.pinned ? PinOff : Pin,
        separator: true,
        disabled: operating || flagsBusy.has(target.path),
        run: () => void updateRepoFlags(target, { pinned: !target.pinned }),
      },
      {
        label: target.syncDisabled ? "允许同步" : "禁止同步",
        icon: target.syncDisabled ? LockKeyholeOpen : LockKeyhole,
        disabled: operating || flagsBusy.has(target.path),
        run: () =>
          void updateRepoFlags(target, { syncDisabled: !target.syncDisabled }),
      },
      {
        label: "在终端打开",
        icon: Terminal,
        separator: true,
        disabled: openingTools.has(target.path),
        run: () => void openTool(target, "terminal"),
      },
      {
        label: "在编辑器打开",
        icon: FileCode2,
        disabled: openingTools.has(target.path),
        run: () => void openTool(target, "editor"),
      },
      {
        label: "移动到分组…",
        icon: FolderInput,
        separator: true,
        run: () => setMovePaths([target.path]),
      },
      {
        label: "复制仓库路径",
        icon: Copy,
        separator: true,
        run: () => {
          void api
            .copy(target.path)
            .then(() => setNotice("已复制仓库路径"))
            .catch((e) => setNotice(errorText(e)));
        },
      },
      {
        label: "复制诊断给 AI",
        icon: ClipboardCopy,
        run: () => void copyDiagnostic(target.path),
      },
      { label: "外部工具设置", icon: Settings2, run: () => setToolsOpen(true) },
      {
        label: "从列表移除…",
        icon: FolderMinus,
        separator: true,
        danger: true,
        disabled: operating,
        run: () => {
          removeSession.current++;
          setRemoveError("");
          setRemoveOrigin(menu?.origin ?? null);
          setRemove(target);
        },
      },
    ];
  }
  useEffect(() => {
    remoteRequest.current++;
    setMenu(null);
  }, [selected, query, filter]);
  const repo = repos.find((r) => r.path === selected),
    status = statuses[selected];
  const isIssue = (r: Repo) =>
    Boolean(
      failures[r.path] ||
        (statuses[r.path] && statuses[r.path].kind !== "synced"),
    );
  const issueCount = repos.filter(isIssue).length,
    syncedCount = repos.filter(
      (r) => statuses[r.path]?.kind === "synced" && !failures[r.path],
    ).length;
  const visible = repos.filter(
    (r) =>
      (!filter || isIssue(r)) &&
      `${r.name} ${r.path}`.toLowerCase().includes(query.toLowerCase()),
  );
  const groupedPaths = new Set(groups.flatMap((g) => g.paths));
  const showGroups = groups.length > 0 || repos.some((r) => r.pinned);
  const pinned = visible.filter((r) => r.pinned);
  const pinFirst = (list: Repo[]) =>
    [...list].sort(
      (a, b) => Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)),
    );
  const sections = [
    ...(pinned.length
      ? [{ key: "pinned", name: "置顶", repos: pinned, automatic: true }]
      : []),
    ...groups.map((g) => ({
      key: `group:${g.name}`,
      name: g.name,
      repos: pinFirst(visible.filter((r) => g.paths.includes(r.path))),
      automatic: false,
    })),
    {
      key: "ungrouped",
      name: "未分组",
      repos: pinFirst(visible.filter((r) => !groupedPaths.has(r.path))),
      automatic: false,
    },
  ].filter((g) => g.repos.length || (groups.length > 0 && !query && !filter));
  const expandedRows = sections.flatMap((g) =>
    showGroups && collapsed.has(g.key)
      ? []
      : g.repos.map((r) => ({ repo: r, section: g.key })),
  );
  const expanded = [
    ...new Map(expandedRows.map(({ repo }) => [repo.path, repo])).values(),
  ];
  function toggleRepoChecked(path: string, shiftKey: boolean, section: string) {
    const anchorIndex = expandedRows.findIndex(
      (r) =>
        r.repo.path === checkAnchor.current?.path &&
        r.section === checkAnchor.current.section,
    );
    const targetIndex = expandedRows.findIndex(
      (r) => r.repo.path === path && r.section === section,
    );
    const paths =
      shiftKey && anchorIndex >= 0 && targetIndex >= 0
        ? expandedRows
            .slice(
              Math.min(anchorIndex, targetIndex),
              Math.max(anchorIndex, targetIndex) + 1,
            )
            .map((r) => r.repo.path)
        : [path];
    if (!shiftKey || anchorIndex < 0) checkAnchor.current = { path, section };
    setChecked((old) => {
      const next = new Set(old);
      const uncheck = old.has(path);
      paths.forEach((p) => (uncheck ? next.delete(p) : next.add(p)));
      return next;
    });
  }
  const checkedRepos = repos.filter((r) => checked.has(r.path));
  const hiddenCheckedCount = checkedRepos.filter(
    (r) => !expanded.some((v) => v.path === r.path),
  ).length;
  const selectedLogs = logs.filter((l) => !selected || l.path === selected);
  const effectivePanelHeight = Math.max(
    106,
    Math.min(
      panelHeight,
      maximumPanelHeight,
      repos.length
        ? 114 +
            (showGroups ? sections.length * 30 : 0) +
            Math.max(expandedRows.length, 1) * REPO_ROW_HEIGHT
        : 180,
    ),
  );
  function findDropGroupKey(ev: PointerEvent): string | null {
    if (typeof document.elementsFromPoint === "function") {
      const elements = document.elementsFromPoint(ev.clientX, ev.clientY);
      for (const el of elements) {
        const drop = el.closest?.("[data-drop-group]");
        if (drop) return drop.getAttribute("data-drop-group");
      }
    }
    if (ev.target instanceof Element) {
      const drop = ev.target.closest("[data-drop-group]");
      if (drop) return drop.getAttribute("data-drop-group");
    }
    return null;
  }
  function startRepoDrag(e: React.PointerEvent, targetRepo: Repo) {
    if (groups.length === 0 || e.button !== 0) return;
    const originEl = e.target as HTMLElement | null;
    if (
      originEl?.closest('input[type="checkbox"], .repo-row-actions, .icon-btn')
    )
      return;
    const dragPaths = checked.has(targetRepo.path)
      ? repos.filter((item) => checked.has(item.path)).map((item) => item.path)
      : [targetRepo.path];
    const label =
      dragPaths.length > 1 ? `${dragPaths.length} 个仓库` : targetRepo.name;
    const startX = e.clientX;
    const startY = e.clientY;
    let active = false;
    let latestTarget: string | null = null;
    const cleanup = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", onKeyDown);
      document.body.classList.remove("is-dragging-repos");
    };
    const cancel = () => {
      cleanup();
      if (active) setDragState(null);
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") cancel();
    };
    const move = (ev: PointerEvent) => {
      if (!active) {
        if (Math.hypot(ev.clientX - startX, ev.clientY - startY) < 6) return;
        active = true;
        document.body.classList.add("is-dragging-repos");
      }
      latestTarget = findDropGroupKey(ev);
      setDragState({
        paths: dragPaths,
        label,
        x: ev.clientX,
        y: ev.clientY,
        targetKey: latestTarget,
      });
    };
    const up = (ev: PointerEvent) => {
      cleanup();
      if (!active) return;
      suppressRepoClick.current = true;
      setTimeout(() => {
        suppressRepoClick.current = false;
      }, 0);
      const dropKey = findDropGroupKey(ev) ?? latestTarget;
      setDragState(null);
      if (!dropKey) return;
      const targetGroup =
        dropKey === "ungrouped"
          ? null
          : dropKey.startsWith("group:")
            ? dropKey.slice(6)
            : undefined;
      if (targetGroup === undefined) return;
      const alreadyInTarget =
        targetGroup === null
          ? dragPaths.every((p) => !groupedPaths.has(p))
          : dragPaths.every((p) =>
              groups.find((g) => g.name === targetGroup)?.paths.includes(p),
            );
      if (alreadyInTarget) return;
      void editGroups({
        action: "move",
        paths: dragPaths,
        group: targetGroup,
      }).catch((err) => setNotice(`移动分组失败：${errorText(err)}`));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", onKeyDown);
  }
  function drag(e: React.PointerEvent) {
    const start = isSide ? e.clientX : e.clientY,
      initial = isSide ? effectivePanelWidth : effectivePanelHeight;
    e.currentTarget.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      if (isSide)
        setPanelWidth(
          Math.max(
            MIN_PANEL_WIDTH,
            Math.min(maximumPanelWidth, initial + ev.clientX - start),
          ),
        );
      else
        setPanelHeight(
          Math.max(
            106,
            Math.min(maximumPanelHeight, initial + ev.clientY - start),
          ),
        );
    };
    const end = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
  }
  return (
    <main className="app">
      <header className="app-header">
        <div className="overview-stats">
          <span>
            <i className="dot synced" />
            {syncedCount} 已同步
          </span>
          <button
            className="attention-overview"
            title="查看具体原因和未提交文件"
            aria-haspopup="dialog"
            disabled={issueCount === 0}
            aria-label={`查看 ${issueCount} 个需关注仓库`}
            onClick={() => {
              setIssuesPath(undefined);
              setIssuesOpen(true);
            }}
          >
            <i className="dot attention" />
            {issueCount} 需关注
            <ChevronDown size={12} />
          </button>
          <BatchReport
            batch={batch}
            onStop={stopBatch}
            onRetry={retryFailed}
            progress={progress}
          />
        </div>
        <div className="header-actions">
          <div className="theme-switcher" role="group" aria-label="外观主题">
            {(
              [
                ["system", "跟随系统", Monitor],
                ["light", "浅色模式", Sun],
                ["dark", "深色模式", Moon],
              ] as const
            ).map(([value, label, Icon]) => (
              <button
                key={value}
                type="button"
                className={theme === value ? "active" : ""}
                aria-label={label}
                aria-pressed={theme === value}
                title={label}
                onClick={() => setTheme(value)}
              >
                <Icon size={14} aria-hidden="true" />
              </button>
            ))}
          </div>
          <button
            className="icon-btn"
            aria-label={layout === "side" ? "切换到上下布局" : "切换到左右布局"}
            title={
              viewportWidth < 1040
                ? "窄窗口自动切换为上下布局"
                : layout === "side"
                  ? "切换到上下布局"
                  : "切换到左右布局"
            }
            disabled={viewportWidth < 1040}
            onClick={() => setLayout(layout === "side" ? "stacked" : "side")}
          >
            {layout === "side" ? <Rows2 size={16} /> : <Columns2 size={16} />}
          </button>
          <IconButton
            label="克隆仓库"
            icon={GitPullRequestArrow}
            disabled={!desktop}
            onClick={() => setAcquire("clone")}
          />
          <IconButton
            label="批量导入"
            icon={FolderInput}
            disabled={!desktop}
            onClick={() => setAcquire("scan")}
          />
          <IconButton
            label="网络设置"
            icon={Settings2}
            disabled={!desktop}
            onClick={() => setNetworkOpen(true)}
          />
          <button
            className="icon-btn"
            title="刷新状态"
            aria-label="刷新本地状态"
            disabled={refreshing}
            onClick={() => {
              void refresh(true);
              if (selected) {
                void loadHistory(selected, limit);
                void loadWorktrees(selected);
                void loadStashes(selected);
              }
            }}
          >
            <RefreshCw size={16} className={refreshing ? "spin" : ""} />
          </button>
          <IconButton
            label="抓取全部"
            icon={CloudDownload}
            disabled={!repos.length || busy.size > 0 || batch?.running}
            onClick={() => void runBatch(repoRef.current, true)}
            title="抓取全部"
          />
          <button
            className="primary"
            disabled={!repos.length || busy.size > 0 || batch?.running}
            onClick={() => void runBatch(repoRef.current)}
          >
            {busy.size ? (
              <LoaderCircle className="spin" size={15} />
            ) : (
              <RefreshCw size={15} />
            )}
            同步全部{repos.length > 0 && <kbd>{repos.length}</kbd>}
          </button>
        </div>
      </header>

      {!desktop && (
        <div className="preview-banner">
          <CircleAlert size={14} />
          浏览器预览模式，请在桌面端管理本地仓库
        </div>
      )}
      {notice && (
        <div className="notice" role="alert">
          <CircleAlert size={16} />
          <span>{notice}</span>
          <button
            aria-label="关闭提示"
            className="icon-btn"
            onClick={() => setNotice("")}
          >
            <X size={14} />
          </button>
        </div>
      )}
      <div
        className={`workspace ${isSide ? "side" : "stacked"} ${isSide && effectivePanelWidth < 300 ? "compact-sidebar" : ""}`}
        style={
          {
            "--repo-row-height": `${REPO_ROW_HEIGHT}px`,
            ...(isSide
              ? {
                  gridTemplateColumns: `${effectivePanelWidth}px 8px minmax(0, 1fr)`,
                }
              : {}),
          } as React.CSSProperties
        }
      >
        <section
          className="repo-panel"
          style={isSide ? undefined : { height: effectivePanelHeight }}
          aria-label="本地仓库"
        >
          <div className="panel-toolbar">
            <div className="section-title">
              <ChevronDown size={14} />
              <span>本地仓库</span>
              <span className="count">{repos.length}</span>
            </div>
            <label className="search">
              <Search size={13} />
              <input
                aria-label="搜索仓库"
                placeholder="搜索仓库…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </label>
            <div className="toolbar-actions">
              <button
                className="icon-btn"
                aria-label="管理仓库分组"
                title="管理仓库分组"
                onClick={() => setGroupsOpen(true)}
              >
                <FolderGit2 size={14} />
              </button>
              <button
                className={`icon-btn ${filter ? "active" : ""}`}
                aria-label="仅显示需关注仓库"
                aria-pressed={filter}
                title="仅显示需关注仓库"
                onClick={() => setFilter((v) => !v)}
              >
                <Settings2 size={14} />
              </button>
              <button
                className="icon-btn"
                aria-label="添加仓库"
                title="添加仓库"
                onClick={() => void pick()}
              >
                <Plus size={15} />
              </button>
              <button
                className="icon-btn"
                aria-label="手动输入仓库路径"
                title="手动输入仓库路径"
                onClick={() => {
                  addSession.current++;
                  setAddError("");
                  setAdding(true);
                }}
              >
                <ChevronDown size={12} />
              </button>
            </div>
          </div>
          <div className="batch-toolbar" aria-label="仓库多选操作">
            <RepoCheckbox
              paths={expanded.map((r) => r.path)}
              checked={checked}
              onToggle={toggleChecked}
              label="全选当前可见仓库"
            />
            <span className="selection-count">
              {checkedRepos.length
                ? `已选 ${checkedRepos.length} 个`
                : "多选仓库"}
            </span>
            {hiddenCheckedCount > 0 && (
              <span className="selection-count">
                （含 {hiddenCheckedCount} 个隐藏项）
              </span>
            )}
            {checkedRepos.length > 0 && (
              <>
                <IconButton
                  label="清空选择"
                  icon={ListX}
                  onClick={() => {
                    checkAnchor.current = null;
                    setChecked(new Set());
                  }}
                />
                <button
                  disabled={batch?.running}
                  onClick={() => void runBatch(checkedRepos)}
                >
                  <RefreshCw size={13} />
                  同步所选
                </button>
                <IconButton
                  label="抓取所选"
                  icon={CloudDownload}
                  disabled={batch?.running}
                  onClick={() => void runBatch(checkedRepos, true)}
                />
                <IconButton
                  label="移动分组"
                  icon={FolderInput}
                  onClick={() => setMovePaths(checkedRepos.map((r) => r.path))}
                />
              </>
            )}
          </div>
          <div className="repo-table">
            <div className="repo-columns">
              <div className="repo-column-labels">
                <span>仓库</span>
                <span>当前分支</span>
                <span>同步状态</span>
                <span className="remote-time">远程更新</span>
              </div>
              <span className="repo-action-heading" />
            </div>
            {!repos.length ? (
              <div className="empty-repos">
                <FolderGit2 size={29} />
                <div>
                  <strong>暂无仓库</strong>
                  <p>添加本地 Git 仓库或 worktree</p>
                </div>
                <button onClick={() => void pick()}>
                  <Plus size={14} />
                  添加仓库
                </button>
              </div>
            ) : !visible.length ? (
              <div className="no-matches">
                没有匹配的仓库
                <button
                  className="text-btn"
                  onClick={() => {
                    setQuery("");
                    setFilter(false);
                  }}
                >
                  清除筛选
                </button>
              </div>
            ) : (
              sections.map((section) => (
                <div
                  key={section.key}
                  role="group"
                  className={`repo-section ${!section.automatic && dragState?.targetKey === section.key ? "is-drop-target" : ""}`}
                  data-drop-group={
                    !section.automatic && groups.length > 0
                      ? section.key
                      : undefined
                  }
                  aria-label={
                    section.automatic ? "置顶仓库" : `仓库分组 ${section.name}`
                  }
                >
                  {showGroups && (
                    <div className="repo-group-heading">
                      <RepoCheckbox
                        paths={section.repos.map((r) => r.path)}
                        checked={checked}
                        onToggle={toggleChecked}
                        label={
                          section.automatic
                            ? "选择置顶仓库"
                            : `选择分组 ${section.name} 中的仓库`
                        }
                      />
                      <button
                        className="text-btn"
                        aria-expanded={!collapsed.has(section.key)}
                        aria-label={`${collapsed.has(section.key) ? "展开" : "折叠"}分组 ${section.name}，${section.repos.length} 个仓库`}
                        title={section.name}
                        onClick={() =>
                          setCollapsed((old) => {
                            const next = new Set(old);
                            if (next.has(section.key)) next.delete(section.key);
                            else next.add(section.key);
                            return next;
                          })
                        }
                      >
                        {collapsed.has(section.key) ? (
                          <ChevronRight size={13} />
                        ) : (
                          <ChevronDown size={13} />
                        )}
                        {section.automatic && (
                          <Pin size={12} aria-hidden="true" />
                        )}
                        <strong>{section.name}</strong>
                        <span className="count">{section.repos.length}</span>
                      </button>
                    </div>
                  )}
                  {(!showGroups || !collapsed.has(section.key)
                    ? section.repos
                    : []
                  ).map((r) => {
                    const s = statuses[r.path],
                      failed = failures[r.path],
                      loading = busy.has(r.path),
                      kind = failed ? "error" : s?.kind;
                    const info = attention(s, failed);
                    const isDragging = dragState?.paths.includes(r.path);
                    return (
                      <div
                        key={r.path}
                        className={`repo-row ${r.path === selected ? "selected" : ""} ${checked.has(r.path) ? "checked" : ""} ${loading ? "operating" : ""} ${isIssue(r) ? "has-issue" : ""} ${isDragging ? "is-dragging" : ""}`}
                        onPointerDown={(e) => startRepoDrag(e, r)}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          const origin =
                            e.currentTarget.querySelector<HTMLButtonElement>(
                              ".repo-select",
                            )!;
                          openRepoMenu(r, origin, e.clientX, e.clientY);
                        }}
                        onKeyDown={(e) => {
                          if (
                            e.key === "ContextMenu" ||
                            (e.shiftKey && e.key === "F10")
                          ) {
                            e.preventDefault();
                            openRepoMenu(r, e.target as HTMLElement);
                          }
                        }}
                      >
                        <RepoCheckbox
                          paths={[r.path]}
                          checked={checked}
                          onToggle={(_, shiftKey) =>
                            toggleRepoChecked(r.path, shiftKey, section.key)
                          }
                          label={`选择仓库 ${r.name}`}
                        />
                        <button
                          className="repo-select"
                          onClick={(e) => {
                            if (suppressRepoClick.current) {
                              e.preventDefault();
                              return;
                            }
                            e.currentTarget.focus();
                            setSelected(r.path);
                            if (e.shiftKey)
                              toggleRepoChecked(r.path, true, section.key);
                            else
                              checkAnchor.current = {
                                path: r.path,
                                section: section.key,
                              };
                          }}
                          onKeyDown={(e) => {
                            if (
                              e.key === " " &&
                              !e.altKey &&
                              !e.ctrlKey &&
                              !e.metaKey
                            ) {
                              e.preventDefault();
                              if (!e.repeat)
                                toggleRepoChecked(
                                  r.path,
                                  e.shiftKey,
                                  section.key,
                                );
                            }
                          }}
                          aria-keyshortcuts="Space Shift+Space"
                          aria-label={`查看仓库 ${r.name}，分支 ${s?.branch ?? "读取中"}，${info.label}，${s?.changed ?? 0} 个未提交改动，待推送 ${s?.ahead ?? 0}，待拉取 ${s?.behind ?? 0}${r.pinned ? "，已置顶" : ""}${r.syncDisabled ? "，禁止同步，仍可抓取" : ""}`}
                          aria-pressed={r.path === selected}
                          title={`${r.path}\n分支：${s?.branch ?? "读取中"}\n${failed || s?.message || "正在读取状态"}\n远程更新：${s?.lastFetched ? new Date(s.lastFetched * 1000).toLocaleString("zh-CN") : "尚未获取"}`}
                        >
                          <span className="repo-name" title={r.path}>
                            <FolderGit2 size={17} />
                            <strong>{r.name}</strong>
                            {r.pinned && (
                              <Pin
                                size={12}
                                className="repo-mark"
                                aria-label="已置顶"
                              />
                            )}
                            {r.syncDisabled && (
                              <LockKeyhole
                                size={12}
                                className="repo-mark sync-disabled-mark"
                                aria-label="禁止同步，仍可抓取"
                              />
                            )}
                            {repos.some(
                              (other) =>
                                other.path !== r.path &&
                                other.commonDir === r.commonDir,
                            ) && (
                              <span
                                className="worktree-tag"
                                title="共享 Git 元数据的 worktree"
                              >
                                WT
                              </span>
                            )}
                          </span>
                          <span
                            className={`branch ${s?.changed ? "has-changes" : ""}`}
                          >
                            <GitBranch size={13} />
                            <span className="ellipsis">
                              {s?.branch === "(detached)"
                                ? "游离 HEAD"
                                : (s?.branch ?? "读取中…")}
                            </span>
                            {!!s?.changed &&
                              !info.label.endsWith("项未提交") && (
                                <span className="changes" title="未提交改动数">
                                  {s.changed} M
                                </span>
                              )}
                          </span>
                          <span className="status-cell">
                            {loading ? (
                              <span className="badge working">
                                <LoaderCircle size={12} className="spin" />
                                操作中
                              </span>
                            ) : kind ? (
                              <span
                                className={`badge ${kind}`}
                                title={info.reason}
                              >
                                <StatusIcon kind={kind} />
                                {info.label}
                              </span>
                            ) : (
                              <span className="muted">正在读取</span>
                            )}
                            {!!s?.ahead && (
                              <span className="delta">
                                <ArrowUp size={11} />
                                {s.ahead}
                              </span>
                            )}
                            {!!s?.behind && (
                              <span className="delta">
                                <ArrowDown size={11} />
                                {s.behind}
                              </span>
                            )}
                          </span>
                          <span
                            className="remote-time"
                            title={
                              s?.lastFetched
                                ? new Date(s.lastFetched * 1000).toLocaleString(
                                    "zh-CN",
                                  )
                                : "尚未抓取"
                            }
                          >
                            {time(s?.lastFetched)}
                          </span>
                        </button>
                        <div className="repo-row-actions">
                          <button
                            className="icon-btn"
                            aria-label={`同步 ${r.name}`}
                            disabled={
                              loading || r.syncDisabled || flagsBusy.has(r.path)
                            }
                            title={
                              r.syncDisabled ? "已禁止同步" : `同步 ${r.name}`
                            }
                            onClick={() => void runSync(r)}
                          >
                            <RefreshCw
                              size={13}
                              className={loading ? "spin" : ""}
                            />
                          </button>
                          <button
                            className="icon-btn"
                            title={`更多操作 ${r.name}`}
                            aria-label={`更多操作 ${r.name}`}
                            aria-haspopup="menu"
                            aria-expanded={
                              menu?.repo.path === r.path &&
                              menu.origin.getAttribute("aria-label") ===
                                `更多操作 ${r.name}`
                            }
                            onClick={(e) => openRepoMenu(r, e.currentTarget)}
                          >
                            <MoreHorizontal size={13} />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              ))
            )}
          </div>
        </section>
        <div
          className="splitter"
          role="separator"
          aria-label={isSide ? "调整仓库列表宽度" : "调整仓库列表高度"}
          aria-orientation={isSide ? "vertical" : "horizontal"}
          aria-valuenow={isSide ? effectivePanelWidth : effectivePanelHeight}
          aria-valuemin={isSide ? MIN_PANEL_WIDTH : 106}
          aria-valuemax={isSide ? maximumPanelWidth : maximumPanelHeight}
          tabIndex={0}
          onPointerDown={drag}
          onKeyDown={(e) => {
            const keys = isSide
              ? ["ArrowLeft", "ArrowRight"]
              : ["ArrowUp", "ArrowDown"];
            if (keys.includes(e.key)) {
              e.preventDefault();
              const delta = e.key === keys[0] ? -20 : 20;
              if (isSide)
                setPanelWidth(
                  Math.max(
                    MIN_PANEL_WIDTH,
                    Math.min(maximumPanelWidth, effectivePanelWidth + delta),
                  ),
                );
              else
                setPanelHeight(
                  Math.max(
                    106,
                    Math.min(maximumPanelHeight, effectivePanelHeight + delta),
                  ),
                );
            }
          }}
        >
          <span />
        </div>
        <section className="detail-panel">
          <div className="detail-heading">
            <div className="detail-name">
              <FolderGit2 size={16} />
              <strong>{repo?.name ?? "提交历史"}</strong>
              {repo && (
                <>
                  <ChevronRight size={13} />
                  <GitBranch size={12} />
                  <button
                    className="text-btn branch-trigger"
                    aria-label="切换分支"
                    disabled={busy.has(repo.path)}
                    onClick={() => setBranchRepo(repo)}
                    title="切换或新建分支"
                  >
                    {status?.branch ?? "读取中"}
                    <ChevronDown size={12} />
                  </button>
                  <span
                    className="detail-remote-time"
                    title={
                      status?.lastFetched
                        ? new Date(status.lastFetched * 1000).toLocaleString(
                            "zh-CN",
                          )
                        : "尚未抓取"
                    }
                  >
                    远程：{time(status?.lastFetched)}
                  </span>
                </>
              )}
            </div>
            {repo && (
              <div className="detail-actions">
                <IconButton
                  label="抓取"
                  icon={CloudDownload}
                  disabled={busy.has(repo.path)}
                  onClick={() => void runSync(repo, true)}
                />
                <IconButton
                  label="同步预览"
                  icon={ScanSearch}
                  disabled={busy.has(repo.path)}
                  onClick={() => setPreviewRepo(repo)}
                />
                <button
                  className="icon-btn"
                  aria-label="当前仓库更多操作"
                  title="更多操作"
                  aria-haspopup="menu"
                  aria-expanded={
                    menu?.repo.path === repo.path &&
                    menu.origin.getAttribute("aria-label") ===
                      "当前仓库更多操作"
                  }
                  onClick={(e) => openRepoMenu(repo, e.currentTarget)}
                >
                  <MoreHorizontal size={16} />
                </button>
              </div>
            )}
          </div>
          {repo && (
            <div
              className={`repo-summary ${failures[selected] ? "error" : (status?.kind ?? "")}`}
            >
              <div>
                {repo.syncDisabled && (
                  <span className="sync-disabled-label">
                    <LockKeyhole size={13} />
                    已禁止同步
                  </span>
                )}
                <span className="summary-icon">
                  {status ? (
                    <StatusIcon
                      kind={failures[selected] ? "error" : status.kind}
                    />
                  ) : (
                    <Activity size={13} />
                  )}
                </span>
                <span>{attention(status, failures[selected]).reason}</span>
              </div>
              {isIssue(repo) && (
                <button
                  className="text-btn"
                  onClick={() => {
                    setIssuesPath(selected);
                    setIssuesOpen(true);
                  }}
                >
                  <FileSearch size={13} aria-hidden="true" />
                  {status?.changed ? "未提交改动" : "查看详情"}
                </button>
              )}
              <button
                className="text-btn"
                disabled={
                  busy.has(selected) ||
                  repo.syncDisabled ||
                  flagsBusy.has(selected)
                }
                title={repo.syncDisabled ? "已禁止同步" : undefined}
                onClick={() => void runSync(repo)}
              >
                {busy.has(selected) ? (
                  <LoaderCircle size={13} className="spin" />
                ) : (
                  <RefreshCw size={13} />
                )}
                同步
              </button>
            </div>
          )}
          <div className="tabs">
            <button
              className={tab === "history" ? "active" : ""}
              onClick={() => setTab("history")}
            >
              <HistoryIcon size={14} />
              提交历史
              {history && (
                <span>
                  {history.commits.length}
                  {history.hasMore ? "+" : ""}
                </span>
              )}
            </button>
            <button
              className={tab === "worktrees" ? "active" : ""}
              onClick={() => {
                setTab("worktrees");
                if (selected) void loadWorktrees(selected);
              }}
            >
              <FolderTree size={14} />
              Worktree
              {worktrees.length > 0 && <span>{worktrees.length}</span>}
            </button>
            <button
              className={tab === "stashes" ? "active" : ""}
              onClick={() => {
                setTab("stashes");
                if (selected) void loadStashes(selected);
              }}
            >
              <Archive size={14} />
              Stash
              {stashes.length > 0 && <span>{stashes.length}</span>}
            </button>
            <button
              className={tab === "logs" ? "active" : ""}
              onClick={() => {
                setTab("logs");
                void refreshLogs();
              }}
            >
              <Terminal size={14} />
              操作日志
              {selectedLogs.some((l) => l.level === "error") && (
                <i className="dot error" />
              )}
            </button>
            <div className="tab-spacer" />
            {tab === "history" && (
              <div className="history-options">
                <IconButton
                  label="比较上游"
                  icon={GitCompareArrows}
                  disabled={!repo}
                  onClick={() => repo && setCompareRepo(repo)}
                />
                <button
                  className="history-scope"
                  role="switch"
                  aria-checked={allBranches}
                  aria-label="显示全部分支"
                  disabled={!repo}
                  title="显示全部分支提交"
                  onClick={() => setAllBranches((value) => !value)}
                >
                  <span>全部分支</span>
                  <span className="switch-track" aria-hidden="true" />
                </button>
                <span className="graph-legend">
                  <i />
                  本地分支
                  <i className="remote" />
                  远程分支
                </span>
              </div>
            )}
          </div>
          {tab === "history" ? (
            <HistoryView
              key={selected}
              repoPath={selected}
              allBranches={allBranches}
              focusSearchToken={focusSearchToken}
              positionKey={`${selected}:${allBranches}`}
              history={selected ? history : emptyHistory}
              loading={historyLoading}
              error={historyError}
              onRetry={() => void loadHistory(selected, limit)}
              onMore={() => {
                const next = limit + 100;
                setLimit(next);
                void loadHistory(selected, next);
              }}
            />
          ) : tab === "worktrees" ? (
            <WorktreePanel
              repoPath={selected}
              worktrees={worktrees}
              loading={worktreesLoading}
              error={worktreesError}
              onRefresh={() => {
                if (selected) void loadWorktrees(selected);
              }}
              onChanged={() => {
                if (selected) void loadWorktrees(selected);
                void reloadRepos();
                void refreshLogs();
              }}
              onOpenTool={(path, kind) => {
                void api
                  .openTool(path, kind)
                  .catch((e) => setNotice(errorText(e)));
              }}
              onNotice={setNotice}
            />
          ) : tab === "stashes" ? (
            <StashPanel
              repoPath={selected}
              stashes={stashes}
              loading={stashesLoading}
              error={stashesError}
              onRefresh={() => {
                if (selected) void loadStashes(selected);
              }}
              onChanged={() => {
                if (selected) void loadStashes(selected);
                void refreshLogs();
              }}
            />
          ) : (
            <OperationLogs logs={logs} repos={repos} selected={selected} />
          )}
        </section>
      </div>
      <footer>
        <span>
          <i className={`dot ${busy.size ? "attention" : "synced"}`} />
          {busy.size ? `${busy.size} 个仓库正在操作` : "就绪"}
        </span>
        <span>v0.1.4</span>
      </footer>
      {menu && repos.some((r) => r.path === menu.repo.path) && (
        <RepoMenu
          key={`${menu.repo.path}:${menu.x}:${menu.y}`}
          {...menu}
          label={`仓库操作 · ${menu.repo.name}`}
          actions={menuActions(menu.repo)}
          onClose={() => setMenu(null)}
        />
      )}
      {acquire && (
        <AcquireDialog
          mode={acquire}
          onClose={() => setAcquire(null)}
          onAdded={async (added) => {
            const existing = new Set(repoRef.current.map((r) => r.path));
            const addedCount = added.filter(
              (r) => !existing.has(r.path),
            ).length;
            await reloadRepos();
            await pooled(added, readStatus);
            await refreshLogs();
            if (added.length) {
              setSelected(
                (added.find((r) => !existing.has(r.path)) ?? added[0]).path,
              );
              setNotice(
                `已处理 ${added.length} 个仓库，其中新增 ${addedCount} 个`,
              );
            }
          }}
        />
      )}
      {previewRepo && (
        <SyncPreviewDialog
          repo={repos.find((r) => r.path === previewRepo.path) ?? previewRepo}
          busy={busy.has(previewRepo.path)}
          onClose={() => setPreviewRepo(null)}
          onSync={() => {
            void runSync(previewRepo);
            setPreviewRepo(null);
          }}
        />
      )}
      {compareRepo && (
        <CompareDialog
          repo={compareRepo}
          onClose={() => setCompareRepo(null)}
        />
      )}
      {toolsOpen && <ToolSettingsDialog onClose={() => setToolsOpen(false)} />}
      {networkOpen && (
        <NetworkSettingsDialog onClose={() => setNetworkOpen(false)} />
      )}
      {adding && (
        <Dialog label="添加本地仓库" onClose={closeAdd}>
          <form
            className="modal"
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => {
              e.preventDefault();
              if (desktop) void addPath(pathInput, true);
              else setAddError("请在桌面应用中添加仓库");
            }}
          >
            <h2>添加本地仓库</h2>
            <input
              autoFocus
              disabled={addSubmitting}
              aria-label="仓库完整路径"
              aria-invalid={Boolean(addError)}
              aria-describedby={addError ? "add-repo-error" : undefined}
              placeholder="输入本地 Git 仓库或 worktree 路径"
              value={pathInput}
              onChange={(e) => {
                setPathInput(e.target.value);
                setAddError("");
              }}
            />
            {addError && (
              <p id="add-repo-error" className="error-text" role="alert">
                {addError}
              </p>
            )}
            <div className="modal-actions">
              <button type="button" onClick={closeAdd}>
                取消
              </button>
              <button
                className="primary"
                disabled={addSubmitting || !pathInput.trim()}
              >
                添加仓库
              </button>
            </div>
          </form>
        </Dialog>
      )}
      {branchRepo && (
        <BranchDialog
          key={`${branchRepo.path}:${branchRevision}`}
          repo={branchRepo}
          onClose={() => setBranchRepo(null)}
          onSwitch={(reference, create) =>
            changeBranch(branchRepo, reference, create)
          }
          onDeleted={() => {
            if (selectedRef.current === branchRepo.path) {
              setLimit(100);
              void loadHistory(branchRepo.path, 100);
            }
            void readStatus(branchRepo);
            void refreshLogs();
          }}
        />
      )}
      {groupsOpen && (
        <RepoGroupsDialog
          groups={groups}
          onEdit={editGroups}
          onClose={() => setGroupsOpen(false)}
        />
      )}
      {movePaths && (
        <MoveReposDialog
          paths={movePaths}
          groups={groups}
          onEdit={editGroups}
          onClose={() => setMovePaths(null)}
        />
      )}
      {fetchChoice && (
        <Dialog label="选择获取远端" onClose={() => setFetchChoice(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <h2>选择远端 · {fetchChoice.repo.name}</h2>
            {fetchChoice.remotes.map((remote) => (
              <button
                key={remote}
                onClick={() => {
                  const target = fetchChoice.repo;
                  setFetchChoice(null);
                  void runSync(target, true, remote);
                }}
              >
                {remote}
              </button>
            ))}
            <button onClick={() => setFetchChoice(null)}>关闭</button>
          </div>
        </Dialog>
      )}
      {issuesOpen && (
        <AttentionDialog
          key={issuesPath ?? "all"}
          repos={repos.filter((r) =>
            issuesPath ? r.path === issuesPath : isIssue(r),
          )}
          statuses={statuses}
          failures={failures}
          initialPath={issuesPath}
          onClose={() => setIssuesOpen(false)}
          onSelect={(target) => {
            setSelected(target.path);
            setQuery("");
            setFilter(true);
            setIssuesOpen(false);
          }}
        />
      )}
      {remove && removeOrigin && (
        <PopConfirm
          key={remove.path}
          origin={removeOrigin}
          label="移除仓库"
          title={`移除 ${remove.name}？`}
          description="仅从列表移除，本地文件不受影响。"
          confirmText="从列表移除"
          busy={removeSubmitting}
          error={removeError}
          onClose={closeRemove}
          onConfirm={() => void removeRepo(remove)}
        />
      )}
      {dragState &&
        createPortal(
          <div
            className="repo-drag-ghost"
            style={{ left: dragState.x + 12, top: dragState.y + 12 }}
            aria-hidden="true"
          >
            <FolderGit2 size={13} />
            <span>{dragState.label}</span>
          </div>,
          document.body,
        )}
    </main>
  );
}
