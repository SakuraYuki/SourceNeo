import { labels, type RepoStatus } from "./types";

export function attention(status?: RepoStatus, failure?: string) {
  if (failure)
    return {
      label: "读取失败",
      reason: failure,
      action: "检查仓库路径、权限或 Git 环境后刷新。",
    };
  if (!status)
    return {
      label: "读取中",
      reason: "正在读取状态",
      action: "请稍候。",
    };
  const reason = status.message;
  if (status.kind === "conflict" || status.conflicts.length)
    return {
      label: `${status.operation ? `${status.operation} · ` : ""}${status.conflicts.length} 项冲突`,
      reason,
      action: status.operation
        ? `同步已暂停且未推送，请解决冲突后继续或中止 ${status.operation}。`
        : "解决冲突并完成当前操作后重试。",
    };
  if (status.operation)
    return {
      label: `${status.operation} 未完成`,
      reason,
      action: `先完成或中止 ${status.operation} 再同步。`,
    };
  if (status.errorKind === "tagConflict" || status.errorKind === "tagFetch")
    return {
      label: status.errorKind === "tagConflict" ? "标签冲突" : "标签获取失败",
      reason,
      action: "核对远端与本地同名标签或网络后重新抓取。",
    };
  if (status.kind === "error")
    return {
      label:
        status.errorKind === "auth"
          ? "认证失败"
          : status.errorKind === "network"
            ? "网络失败"
            : "同步失败",
      reason,
      action:
        status.errorKind === "auth"
          ? "在终端完成 Git 认证后重试。"
          : status.errorKind === "network"
            ? "检查网络和远端连接后重试。"
            : "查看错误或复制诊断信息后重试。",
    };
  if (status.head === "(initial)")
    return {
      label: "尚无提交",
      reason,
      action: "先创建首次提交，再关联上游分支。",
    };
  if (status.branch === "(detached)")
    return {
      label: "游离 HEAD",
      reason,
      action: status.changed
        ? "先保存当前改动，再切换到本地分支。"
        : "切换到本地分支，或基于当前提交新建分支。",
    };
  if (!status.upstream)
    return {
      label: "未设上游",
      reason,
      action: status.changed
        ? "先提交改动，再为当前分支设置上游。"
        : "为当前分支设置上游，或切换到已有远程分支。",
    };
  if (status.kind === "diverged")
    return {
      label: "分支已分叉",
      reason,
      action:
        "工作区干净时可直接同步，按 Git 的 pull.rebase / pull.ff 配置整合提交。",
    };
  const dirty = status.changed > 0;
  if (status.kind === "ahead" || status.kind === "behind")
    return {
      label: `${labels[status.kind]} ${status.kind === "ahead" ? status.ahead : status.behind}`,
      reason,
      action: dirty ? "先提交本地改动，再同步。" : "点击同步更新并推送。",
    };
  if (status.kind === "attention" && status.reason === "upstreamMissing")
    return {
      label: "上游已失效",
      reason,
      action: "远端分支已不存在，请重新设置上游。",
    };
  if (dirty)
    return {
      label: `${status.changed} 项未提交`,
      reason: `${status.changed} 个文件有未提交改动`,
      action: "查看下方改动文件，提交后再同步。",
    };
  return {
    label: labels[status.kind],
    reason,
    action:
      status.kind === "synced"
        ? "已与本地记录的远端状态一致。"
        : "查看原因并处理后刷新。",
  };
}

export function workingFileLabel(status: string) {
  if (["DD", "AU", "UD", "UA", "DU", "AA", "UU"].includes(status))
    return "冲突";
  if (status === "??") return "未跟踪";
  const labels: string[] = [];
  if (status[0] && status[0] !== " ") labels.push("已暂存");
  if (status[1] && status[1] !== " ") labels.push("未暂存");
  return labels.join(" / ") || "改动";
}

export function workingFileKind(status: string) {
  if (["DD", "AU", "UD", "UA", "DU", "AA", "UU"].includes(status))
    return "冲突";
  if (status === "??") return "新增";
  if (status.includes("R")) return "重命名";
  if (status.includes("D")) return "删除";
  if (status.includes("A")) return "新增";
  if (status.includes("T")) return "类型变化";
  return "修改";
}
