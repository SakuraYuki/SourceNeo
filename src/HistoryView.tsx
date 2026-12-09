import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  ChevronDown,
  GitBranch,
  GitCommitHorizontal,
  LoaderCircle,
  Search,
  X,
} from "lucide-react";
import { api } from "./api";
import {
  errorText,
  type Commit,
  type History,
  type HistoryPage,
  type HistoryQuery,
} from "./types";
import {
  createGraphLayout,
  palette,
  segmentPath,
  type GraphRow,
} from "./graph";
import { CommitDetails } from "./CommitDetails";

const ROW = 32;
const positions = new Map<string, { first: string; top: number }>();

const searchFields: {
  value: HistoryQuery["field"];
  label: string;
  placeholder: string;
}[] = [
  { value: "message", label: "说明", placeholder: "搜索提交说明…" },
  { value: "author", label: "作者", placeholder: "按作者搜索…" },
  { value: "sha", label: "SHA", placeholder: "输入提交 SHA…" },
  {
    value: "file",
    label: "文件",
    placeholder: "按文件路径搜索，如 src/App.tsx…",
  },
];

function refLabel(ref: string) {
  return ref.replace(/^refs\/(heads|remotes|tags)\//, "");
}
function commitTime(value: string) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return value;
  const pad = (part: number) => String(part).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

export function HistoryView({
  repoPath,
  allBranches = false,
  focusSearchToken = 0,
  history,
  loading,
  error,
  onMore,
  onRetry,
  positionKey,
}: {
  repoPath: string;
  allBranches?: boolean;
  focusSearchToken?: number;
  history: History | null;
  loading: boolean;
  error: string;
  onMore: () => void;
  onRetry: () => void;
  positionKey?: string;
}) {
  const container = useRef<HTMLDivElement>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const [scroll, setScroll] = useState(0);
  const [height, setHeight] = useState(400);
  const [selected, setSelected] = useState<Commit | null>(null);

  // Inline commit search state
  const [searchField, setSearchField] =
    useState<HistoryQuery["field"]>("message");
  const [searchText, setSearchText] = useState("");
  const [activeQuery, setActiveQuery] = useState<HistoryQuery | null>(null);
  const [searchResult, setSearchResult] = useState<HistoryPage | null>(null);
  const [searchBusy, setSearchBusy] = useState(false);
  const [searchError, setSearchError] = useState("");
  const searchRequest = useRef(0);
  const searchDebounce = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  );
  const executed = useRef<{ query: HistoryQuery; all: boolean } | null>(null);

  const clearSearch = useCallback(() => {
    clearTimeout(searchDebounce.current);
    searchRequest.current++;
    setSearchText("");
    setActiveQuery(null);
    setSearchResult(null);
    setSearchError("");
    setSearchBusy(false);
    executed.current = null;
    setSelected(null);
  }, []);

  const runSearch = useCallback(
    async (
      field: HistoryQuery["field"],
      text: string,
      scopeAll: boolean,
      more = false,
      snapshot: string | null = null,
      offset = 0,
    ) => {
      const trimmed = text.trim();
      if (!trimmed || !repoPath) {
        if (!more) {
          searchRequest.current++;
          setActiveQuery(null);
          setSearchResult(null);
          setSearchError("");
          setSearchBusy(false);
          executed.current = null;
        }
        return;
      }
      const query: HistoryQuery = { field, text: trimmed };
      const id = ++searchRequest.current;
      setSearchBusy(true);
      setSearchError("");
      if (!more) {
        executed.current = { query, all: scopeAll };
        setActiveQuery(query);
        setSearchResult(null);
        setSelected(null);
      }
      try {
        const page = await api.historyPage(
          repoPath,
          more ? (executed.current?.all ?? scopeAll) : scopeAll,
          more ? (executed.current?.query ?? query) : query,
          more ? snapshot : null,
          more ? offset : 0,
        );
        if (id === searchRequest.current) {
          setSearchResult((previous) => ({
            ...page,
            commits: [
              ...(more ? (previous?.commits ?? []) : []),
              ...page.commits,
            ],
          }));
        }
      } catch (e) {
        if (id === searchRequest.current) setSearchError(errorText(e));
      } finally {
        if (id === searchRequest.current) setSearchBusy(false);
      }
    },
    [repoPath],
  );

  // Clean up timers & stale requests on unmount
  useEffect(() => {
    return () => {
      clearTimeout(searchDebounce.current);
      searchRequest.current++;
    };
  }, []);

  // Focus inline search bar when requested from context menu
  useEffect(() => {
    if (focusSearchToken > 0) {
      searchInput.current?.focus();
      searchInput.current?.select();
    }
  }, [focusSearchToken]);

  // Re-run active search when allBranches toggles (except SHA which is repo-wide)
  const prevAllBranches = useRef(allBranches);
  useEffect(() => {
    if (prevAllBranches.current === allBranches) return;
    prevAllBranches.current = allBranches;
    if (activeQuery && activeQuery.field !== "sha") {
      clearTimeout(searchDebounce.current);
      void runSearch(activeQuery.field, activeQuery.text, allBranches, false);
    }
  }, [allBranches, activeQuery, runSearch]);

  const isSearching = Boolean(activeQuery);

  const graph = useRef({
    commits: [] as Commit[],
    rows: [] as GraphRow[],
    append: createGraphLayout(),
  });
  const rows = useMemo(() => {
    const commits = history?.commits ?? [];
    const previous = graph.current;
    if (
      commits.length < previous.commits.length ||
      !previous.commits.every((c, i) => c === commits[i])
    ) {
      graph.current = { commits: [], rows: [], append: createGraphLayout() };
    }
    const state = graph.current;
    state.rows = [
      ...state.rows,
      ...state.append(commits.slice(state.commits.length)),
    ];
    state.commits = commits;
    return state.rows;
  }, [history]);
  const graphWidth = Math.max(64, ...rows.map((r) => r.width * 18 + 16));
  const columns = `${graphWidth}px minmax(200px,1fr) 130px 156px`;
  const showRows = !isSearching && !error && rows.length > 0;
  useEffect(() => {
    if (!container.current) return;
    const observer = new ResizeObserver((e) =>
      setHeight(e[0].contentRect.height),
    );
    observer.observe(container.current);
    return () => observer.disconnect();
  }, [showRows]);
  useLayoutEffect(() => {
    setSelected(null);
    const remembered = positionKey ? positions.get(positionKey) : undefined;
    const top =
      remembered?.first === history?.commits[0]?.hash
        ? Math.min(
            remembered?.top ?? 0,
            Math.max(0, (history?.commits.length ?? 0) * ROW - ROW),
          )
        : 0;
    setScroll(top);
    if (container.current) container.current.scrollTop = top;
  }, [repoPath, positionKey, history?.commits[0]?.hash, showRows]);
  const start = Math.max(0, Math.floor(scroll / ROW) - 8),
    end = Math.min(rows.length, Math.ceil((scroll + height) / ROW) + 8);
  const activeFieldMeta =
    searchFields.find((f) => f.value === searchField) ?? searchFields[0];

  return (
    <div
      className="history-content"
      style={{ "--commit-row-height": `${ROW}px` } as React.CSSProperties}
    >
      {repoPath && (
        <div className="history-search-bar">
          <div
            className="history-search-fields"
            role="group"
            aria-label="搜索字段"
          >
            {searchFields.map((field) => (
              <button
                key={field.value}
                type="button"
                className={searchField === field.value ? "active" : ""}
                aria-pressed={searchField === field.value}
                onClick={() => {
                  setSearchField(field.value);
                  clearTimeout(searchDebounce.current);
                  if (searchText.trim()) {
                    void runSearch(field.value, searchText, allBranches, false);
                  }
                }}
              >
                {field.label}
              </button>
            ))}
          </div>
          <form
            className="history-search-form"
            onSubmit={(e) => {
              e.preventDefault();
              clearTimeout(searchDebounce.current);
              void runSearch(searchField, searchText, allBranches, false);
            }}
          >
            <Search size={13} aria-hidden="true" />
            <input
              ref={searchInput}
              aria-label="搜索提交内容"
              placeholder={activeFieldMeta.placeholder}
              value={searchText}
              onChange={(e) => {
                const value = e.target.value;
                setSearchText(value);
                clearTimeout(searchDebounce.current);
                if (!value.trim()) {
                  searchRequest.current++;
                  setActiveQuery(null);
                  setSearchResult(null);
                  setSearchError("");
                  setSearchBusy(false);
                  executed.current = null;
                  return;
                }
                searchDebounce.current = setTimeout(() => {
                  void runSearch(searchField, value, allBranches, false);
                }, 320);
              }}
              onKeyDown={(e) => {
                if (e.key === "Escape" && (searchText || isSearching)) {
                  e.preventDefault();
                  clearSearch();
                }
              }}
            />
            {searchBusy && (
              <LoaderCircle
                size={13}
                className="spin muted"
                aria-hidden="true"
              />
            )}
            {(searchText || isSearching) && (
              <button
                type="button"
                className="icon-btn history-search-clear"
                aria-label="清空提交搜索"
                title="清空搜索"
                onClick={clearSearch}
              >
                <X size={13} />
              </button>
            )}
          </form>
          {isSearching && (
            <div className="history-search-meta" role="status">
              {searchBusy && !searchResult ? (
                <span>搜索中…</span>
              ) : searchResult ? (
                <span>
                  命中 {searchResult.commits.length}
                  {searchResult.hasMore ? "+" : ""} 条
                  {searchResult.shallow ? " · 浅克隆" : ""}
                </span>
              ) : null}
              <button type="button" className="text-btn" onClick={clearSearch}>
                清空
              </button>
            </div>
          )}
        </div>
      )}

      {isSearching ? (
        searchError ? (
          <div className="history-empty">
            <p role="alert" className="error-text">
              {searchError}
            </p>
            <button
              onClick={() =>
                activeQuery &&
                void runSearch(
                  activeQuery.field,
                  activeQuery.text,
                  allBranches,
                  false,
                )
              }
            >
              重试搜索
            </button>
          </div>
        ) : searchBusy && !searchResult ? (
          <div className="history-empty">
            <LoaderCircle size={24} className="spin" />
            <p>正在搜索提交…</p>
          </div>
        ) : !searchResult?.commits.length ? (
          <div className="history-empty">
            <Search size={26} />
            <p>未找到匹配的提交</p>
            <button className="text-btn" onClick={clearSearch}>
              返回提交历史
            </button>
          </div>
        ) : (
          <>
            <div className="history-columns search-result-columns">
              <span>SHA</span>
              <span>提交说明</span>
              <span>作者</span>
              <span>提交时间</span>
            </div>
            <div className="history-scroll">
              {searchResult.commits.map((c) => (
                <button
                  key={c.hash}
                  className={`search-commit-row ${selected?.hash === c.hash ? "selected" : ""}`}
                  onClick={() => setSelected(c)}
                  aria-pressed={selected?.hash === c.hash}
                  title={`${c.hash}\n${c.subject}`}
                >
                  <code className="search-commit-sha">
                    {c.hash.slice(0, 7)}
                  </code>
                  <span className="commit-subject">
                    {c.refs.map((ref) => (
                      <span
                        key={ref}
                        className={`ref ${ref === "HEAD" ? "head" : ref.startsWith("refs/remotes/") ? "remote" : ref.startsWith("refs/tags/") ? "tag" : ""}`}
                      >
                        {ref !== "HEAD" && <GitBranch size={10} />}{" "}
                        {refLabel(ref)}
                      </span>
                    ))}
                    <span className="subject-text">{c.subject}</span>
                  </span>
                  <span className="muted ellipsis">{c.author}</span>
                  <time
                    className="muted mono commit-date"
                    dateTime={c.date}
                    title="提交时间"
                  >
                    {commitTime(c.date)}
                  </time>
                </button>
              ))}
              <div className="load-more">
                {searchResult.hasMore && searchResult.commits.length < 5000 ? (
                  <button
                    disabled={searchBusy}
                    onClick={() =>
                      activeQuery &&
                      void runSearch(
                        activeQuery.field,
                        activeQuery.text,
                        allBranches,
                        true,
                        searchResult.snapshot,
                        searchResult.commits.length,
                      )
                    }
                  >
                    <ChevronDown size={14} />
                    {searchBusy ? "正在加载…" : "加载更多搜索结果"}
                  </button>
                ) : searchResult.hasMore ? (
                  <span>已达 5,000 条上限，请缩小搜索范围</span>
                ) : (
                  <span>已显示全部匹配结果</span>
                )}
              </div>
            </div>
          </>
        )
      ) : (
        <>
          {history?.shallow && (
            <div className="inline-note">浅克隆仓库 · 历史在克隆边界截断</div>
          )}
          {error ? (
            <div className="history-empty">
              <p className="error-text">{error}</p>
              <button onClick={onRetry}>重试加载</button>
            </div>
          ) : !rows.length ? (
            <div className="history-empty">
              <GitCommitHorizontal size={30} />
              <p>{loading ? "正在读取提交历史…" : "暂无提交历史"}</p>
            </div>
          ) : (
            <>
              <div
                className="history-columns"
                style={{
                  gridTemplateColumns: columns,
                }}
              >
                <span>提交图</span>
                <span>提交 / 分支</span>
                <span>作者</span>
                <span title="按本地时区显示">提交时间</span>
              </div>
              <div
                className="history-scroll"
                ref={container}
                onScroll={(e) => {
                  const top = e.currentTarget.scrollTop;
                  setScroll(top);
                  if (positionKey && history?.commits[0]) {
                    positions.delete(positionKey);
                    positions.set(positionKey, {
                      first: history.commits[0].hash,
                      top,
                    });
                    if (positions.size > 16)
                      positions.delete(positions.keys().next().value!);
                  }
                }}
              >
                <div
                  style={{
                    height: rows.length * ROW,
                    position: "relative",
                    minWidth: graphWidth + 536,
                  }}
                >
                  {rows.slice(start, end).map((row, i) => (
                    <button
                      key={row.commit.hash}
                      className={`commit-row ${selected?.hash === row.commit.hash ? "selected" : ""}`}
                      style={{
                        top: (start + i) * ROW,
                        gridTemplateColumns: columns,
                      }}
                      onClick={() => setSelected(row.commit)}
                      title={`${row.commit.hash}\n父提交：${row.commit.parents.join(", ") || "无（根提交）"}\n${row.commit.subject}`}
                    >
                      <svg width={graphWidth} height={ROW} aria-hidden="true">
                        {row.segments.map((s, j) => (
                          <path
                            key={j}
                            d={segmentPath(s, ROW)}
                            fill="none"
                            stroke={palette[s.color]}
                            strokeWidth={1.8}
                          />
                        ))}
                        <circle
                          cx={16 + row.lane * 18}
                          cy={ROW / 2}
                          r={row.commit.parents.length > 1 ? 5 : 4}
                          fill="var(--panel)"
                          stroke={palette[row.color]}
                          strokeWidth={2}
                        />
                        {row.commit.parents.length > 1 && (
                          <circle
                            cx={16 + row.lane * 18}
                            cy={ROW / 2}
                            r={1.8}
                            fill={palette[row.color]}
                          />
                        )}
                      </svg>
                      <span className="commit-subject">
                        {row.commit.refs.map((ref) => (
                          <span
                            key={ref}
                            className={`ref ${ref === "HEAD" ? "head" : ref.startsWith("refs/remotes/") ? "remote" : ref.startsWith("refs/tags/") ? "tag" : ""}`}
                          >
                            {ref !== "HEAD" && <GitBranch size={10} />}{" "}
                            {refLabel(ref)}
                          </span>
                        ))}
                        <span className="subject-text">
                          {row.commit.subject}
                        </span>
                        <code>{row.commit.hash.slice(0, 7)}</code>
                      </span>
                      <span className="muted ellipsis">
                        {row.commit.author}
                      </span>
                      <time
                        className="muted mono commit-date"
                        dateTime={row.commit.date}
                        title="提交时间（本地时区）"
                      >
                        {commitTime(row.commit.date)}
                      </time>
                    </button>
                  ))}
                </div>
                <div className="load-more">
                  {history?.hasMore && rows.length < 5000 ? (
                    <button disabled={loading} onClick={onMore}>
                      <ChevronDown size={14} />
                      {loading ? "正在加载…" : "加载更早的 100 条提交"}
                    </button>
                  ) : (
                    <span>
                      {history?.hasMore
                        ? "已显示 5,000 条提交"
                        : "已到达提交起点"}
                    </span>
                  )}
                </div>
              </div>
            </>
          )}
        </>
      )}
      {selected && (
        <CommitDetails
          key={`${repoPath}:${selected.hash}`}
          repoPath={repoPath}
          commit={selected}
          onClose={() => setSelected(null)}
        />
      )}
    </div>
  );
}
