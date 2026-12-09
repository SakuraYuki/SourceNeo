// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { ToolSettingsDialog } from "./ExternalTools";
import { installDomMocks } from "./test/fixtures";

const api = vi.hoisted(() => ({
  toolSettings: vi.fn(),
  toolSuggestions: vi.fn(),
  saveToolSettings: vi.fn(),
  pickTool: vi.fn(),
}));
vi.mock("./api", () => ({ api }));

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
});

it("prevents edits being silently discarded while settings are being saved", async () => {
  installDomMocks();
  api.toolSettings.mockResolvedValue({ terminal: "", editor: "" });
  api.toolSuggestions.mockResolvedValue({ terminals: [], editors: [] });
  api.saveToolSettings.mockReturnValue(new Promise(() => {}));
  render(<ToolSettingsDialog onClose={vi.fn()} />);
  const editor = await screen.findByLabelText("编辑器可执行文件");
  fireEvent.change(editor, { target: { value: "C:/tools/editor.exe" } });
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  expect((editor as HTMLInputElement).disabled).toBe(true);
  expect(
    (screen.getByLabelText("终端可执行文件") as HTMLInputElement).disabled,
  ).toBe(true);
});

it("shows detected and suggested paths for VS Code, Cursor, Winc, and supports browse/clear", async () => {
  installDomMocks();
  api.toolSettings.mockResolvedValue({ terminal: "", editor: "" });
  api.toolSuggestions.mockResolvedValue({
    terminals: [
      {
        name: "Terminal",
        path: "/System/Applications/Utilities/Terminal.app",
        installed: true,
        isDefault: true,
      },
      {
        name: "iTerm",
        path: "/Applications/iTerm.app",
        installed: false,
        isDefault: false,
      },
    ],
    editors: [
      {
        name: "VS Code",
        path: "/Applications/Visual Studio Code.app",
        installed: true,
        isDefault: true,
      },
      {
        name: "Cursor",
        path: "/Applications/Cursor.app",
        installed: true,
        isDefault: false,
      },
      {
        name: "Winc",
        path: "/Applications/Winc.app",
        installed: false,
        isDefault: false,
      },
    ],
  });
  api.pickTool.mockResolvedValue("/Applications/Warp.app");
  api.saveToolSettings.mockResolvedValue(undefined);
  const onClose = vi.fn();

  render(<ToolSettingsDialog onClose={onClose} />);
  const editorInput = (await screen.findByLabelText(
    "编辑器可执行文件",
  )) as HTMLInputElement;
  const terminalInput = screen.getByLabelText(
    "终端可执行文件",
  ) as HTMLInputElement;

  const cursorBtn = screen.getByRole("button", { name: /Cursor/ });
  const wincBtn = screen.getByRole("button", { name: /Winc/ });
  expect(screen.getByRole("button", { name: /VS Code.*默认/ })).toBeTruthy();
  expect(cursorBtn.textContent).toContain("已检测");
  expect(wincBtn.getAttribute("title")).toBe("/Applications/Winc.app");

  fireEvent.click(cursorBtn);
  expect(editorInput.value).toBe("/Applications/Cursor.app");
  expect(cursorBtn.getAttribute("aria-pressed")).toBe("true");

  fireEvent.click(wincBtn);
  expect(editorInput.value).toBe("/Applications/Winc.app");
  expect(wincBtn.getAttribute("aria-pressed")).toBe("true");

  fireEvent.click(screen.getByRole("button", { name: "浏览终端可执行文件" }));
  await waitFor(() =>
    expect(terminalInput.value).toBe("/Applications/Warp.app"),
  );

  fireEvent.click(screen.getByRole("button", { name: "清空终端可执行文件" }));
  expect(terminalInput.value).toBe("");

  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  await waitFor(() => expect(onClose).toHaveBeenCalledOnce());
  expect(api.saveToolSettings).toHaveBeenCalledWith({
    terminal: "",
    editor: "/Applications/Winc.app",
  });
});
