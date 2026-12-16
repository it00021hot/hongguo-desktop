---
name: hongguo-dev
description: 番果（guava）NSH 客户端开发规范。改动 crates/hongguo-nsh 的界面、交互、服务接入或播放呈现，或需本仓库构建与验证约定时使用。
---

# 番果 NSH 开发

参考都在 `references/`，按改动范围查阅：

| 改动 | 参考 |
| --- | --- |
| NSH 界面、控件、生命周期与验证 | [NSH 接入说明](references/nsh.md)、`crates/hongguo-nsh/DESIGN.md` |
| service、API、store 与事件契约 | [业务契约](references/ipc.md)、[后端规范](references/backend.md)、`docs/project-structure.md` |
| 官方接口与行为逆向 | [逆向规范](references/reverse.md)、`docs/hongguo-api-endpoints.md` |
| 环境、命令、lint 闸门、提交与打包 | [开发流程](references/workflow.md) |

- 结构边界见 `docs/project-structure.md`：功能状态与呈现归 `features/`，共享控件归 `ui/`，窗口与导航装配归 `shell/`。
- UI 与平台装配遵循 `nsh`、`nsh-design-guides`；通用控件通过本壳 `ui` 构建，功能专用呈现归 `features/<功能>/presentation` 并组合共享控件；采用语义令牌与设计文档规定的交互、动效和可访问性。
- 组件只执行一次，变化值通过 signal/memo/闭包绑定；异步结果须隔离 owner 与来源代次。
- 业务调用直接经共享 service，原生组件事件边界使用具名 serde 类型。
- 接口以 `docs/hongguo-api-endpoints.md` 的请求、响应与实测效果为准；逆向分析参考 `references/reverse.md`。
- 旧 Tauri/GPUI 壳的文档与代码只在备份分支 `codex/backup-tauri-final`，不据此恢复。
- 运行验证使用自建实例与独立数据目录，不操作用户活跃账号、窗口或数据库。

收尾按 `references/workflow.md` 执行与改动相应的检查，并分别报告真实平台运行与交叉编译结果。
