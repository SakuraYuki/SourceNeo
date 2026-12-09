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
import { StashPanel } from "./StashPanel";
import { installDomMocks } from "./test/fixtures";
import type { StashEntry } from "./types";

const api = vi.hoisted(() => ({
  stashChanges: vi.fn(),
  stashDiff: vi.fn(),
  dropStash: vi.fn(),
}));
vi.mock("./api", () => ({ api }));

const stashes: StashEntry[] = [
  {
    reference: "stash@{0}",
    hash: "aaaa11112222",
    branch: "main",
    message: "WIP on main: quick fix",
    date: "2026-10-20T10:30:00Z",
  },
  {
    reference: "stash@{1}",
    hash: "bbbb33334444",
    branch: "feat/ui",
    message: "layout draft",
    date: "2026-10-19T08:00:00Z",
  },
];

beforeEach(() => {
  vi.resetAllMocks();
  installDomMocks();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("loads stash changed files and renders file diff when a stash is selected", async () => {
  api.stashChanges.mockResolvedValue([
    { path: "src/App.tsx", oldPath: null, status: "M" },
    { path: "README.md", oldPath: null, status: "A" },
  ]);
  api.stashDiff
    .mockResolvedValueOnce("+added line\n-removed line")
    .mockResolvedValueOnce("+readme line");

  render(
    <StashPanel
      repoPath="/test/repo"
      stashes={stashes}
      loading={false}
      error=""
      onRefresh={vi.fn()}
      onChanged={vi.fn()}
    />,
  );

  fireEvent.click(screen.getByText("WIP on main: quick fix"));
  await screen.findByText("+added line");
  expect(api.stashChanges).toHaveBeenCalledWith("/test/repo", "stash@{0}");
  expect(api.stashDiff).toHaveBeenCalledWith(
    "/test/repo",
    "stash@{0}",
    "src/App.tsx",
  );

  fireEvent.click(screen.getByRole("button", { name: "A README.md" }));
  await screen.findByText("+readme line");
  expect(api.stashDiff).toHaveBeenLastCalledWith(
    "/test/repo",
    "stash@{0}",
    "README.md",
  );
});

it("drops a stash after confirmation and notifies parent", async () => {
  api.dropStash.mockResolvedValue(undefined);
  const onChanged = vi.fn();

  render(
    <StashPanel
      repoPath="/test/repo"
      stashes={stashes}
      loading={false}
      error=""
      onRefresh={vi.fn()}
      onChanged={onChanged}
    />,
  );

  fireEvent.click(screen.getByRole("button", { name: "删除 stash@{0}" }));
  const confirm = screen.getByRole("dialog", { name: "删除 Stash 确认" });
  fireEvent.click(within(confirm).getByRole("button", { name: "删除" }));

  await waitFor(() =>
    expect(api.dropStash).toHaveBeenCalledWith(
      "/test/repo",
      "stash@{0}",
      "aaaa11112222",
    ),
  );
  await waitFor(() => expect(onChanged).toHaveBeenCalledOnce());
});
