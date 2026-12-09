// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { WorktreePanel } from "./WorktreePanel";
import { installDomMocks } from "./test/fixtures";
import type { Worktree } from "./types";

const api = vi.hoisted(() => ({
  removeWorktree: vi.fn(),
  copy: vi.fn(),
}));
vi.mock("./api", () => ({ api }));

const sampleWorktrees: Worktree[] = [
  {
    path: "/repos/main",
    head: "1111111aaaa",
    branch: "main",
    detached: false,
    bare: false,
    main: true,
    current: true,
    locked: false,
    lockReason: null,
    prunable: false,
    pruneReason: null,
  },
  {
    path: "/repos/wt-feature",
    head: "2222222bbbb",
    branch: "feature/x",
    detached: false,
    bare: false,
    main: false,
    current: false,
    locked: true,
    lockReason: "mounted on disk",
    prunable: false,
    pruneReason: null,
  },
  {
    path: "/repos/wt-stale",
    head: "3333333cccc",
    branch: null,
    detached: true,
    bare: false,
    main: false,
    current: false,
    locked: false,
    lockReason: null,
    prunable: true,
    pruneReason: "gitdir missing",
  },
];

beforeEach(() => {
  vi.resetAllMocks();
  installDomMocks();
  api.copy.mockResolvedValue(undefined);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("renders worktree tags and protects main/current worktree from deletion", () => {
  render(
    <WorktreePanel
      repoPath="/repos/main"
      worktrees={sampleWorktrees}
      loading={false}
      error=""
      onRefresh={vi.fn()}
      onChanged={vi.fn()}
    />,
  );
  expect(screen.getByText("主工作树")).toBeTruthy();
  expect(screen.getByText("当前")).toBeTruthy();
  expect(screen.getByText("已锁定")).toBeTruthy();
  expect(screen.getByText("目录已失效")).toBeTruthy();
  expect(screen.getByText("游离 HEAD")).toBeTruthy();
  expect(
    screen.queryByRole("button", { name: "删除 Worktree main" }),
  ).toBeNull();
  expect(
    screen.getByRole("button", { name: "删除 Worktree wt-feature" }),
  ).toBeTruthy();
});

it("deletes a worktree and upgrades to force deletion on dirty/locked errors", async () => {
  api.removeWorktree
    .mockRejectedValueOnce({
      kind: "dirty",
      message: "工作树存在未提交改动",
    })
    .mockResolvedValueOnce(undefined);
  const onChanged = vi.fn();

  render(
    <WorktreePanel
      repoPath="/repos/main"
      worktrees={sampleWorktrees}
      loading={false}
      error=""
      onRefresh={vi.fn()}
      onChanged={onChanged}
    />,
  );

  fireEvent.click(
    screen.getByRole("button", { name: "删除 Worktree wt-feature" }),
  );
  const dialog = screen.getByRole("dialog", { name: "删除 Worktree 确认" });
  fireEvent.click(within(dialog).getByRole("button", { name: "删除" }));

  await within(dialog).findByText("工作树存在未提交改动");
  expect(api.removeWorktree).toHaveBeenCalledWith(
    "/repos/main",
    "/repos/wt-feature",
    false,
  );

  fireEvent.click(within(dialog).getByRole("button", { name: "强制删除" }));
  await waitFor(() =>
    expect(api.removeWorktree).toHaveBeenLastCalledWith(
      "/repos/main",
      "/repos/wt-feature",
      true,
    ),
  );
  await waitFor(() => expect(onChanged).toHaveBeenCalledOnce());
});
