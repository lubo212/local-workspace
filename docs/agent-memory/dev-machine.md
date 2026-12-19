# 开发机

记录日期：2026-12-11。2026-12-11 已从本机用 SSH 密钥免密登录验证通过。

这是开发机，不是个人工作台的数据机。数据仍在 VPS `124.222.242.120`，部署规则见 [preferences.md](preferences.md) 和 `docs/deploy.md`。不要把密钥或密码写进本仓库。

## 登录

```bash
ssh root@bollu-any7.devcloud.woa.com -p 36000
```

- 主机：`bollu-any7.devcloud.woa.com`
- 端口：`36000`（必须显式指定；`*.devcloud.woa.com` 的本机 SSH 配置没有默认端口）
- 用户：`root`
- 鉴权：本机 `~/.ssh/config` 对 `*.devcloud.woa.com` 已包含密钥，`BatchMode` 可登录

## 环境（2026-12-11 实测）

| 项 | 值 |
|----|----|
| 主机名 | `VM-240-191-tencentos` |
| 内网 IP | `21.130.240.191` |
| 系统 | TencentOS Server 4.4 |
| 内核 | Linux 6.6.119-49.27.tl4.x86_64 |
| 架构 | x86_64 |
| CPU / 内存 | 32 核 / 62Gi（可用约 60Gi） |
| 根盘 | 100G，已用约 13G |
| 时区 | Asia/Shanghai |

已安装：git 2.43.7、Python 3.11.6、Docker 28.4.0。未安装：node、pnpm、npm、rustc、cargo、java、go。远程已经有 Cursor server 目录。

## Web 端口（2026-12-11 实测）

工作台端口可以双向互通。本机地址是 SSH 看到的 `10.91.104.68`，开发机地址是 `21.130.240.191`。两边临时监听后，HTTP 都返回了 200：

| 方向 | 5173（Web） | 8787（API） |
|------|-------------|-------------|
| 本机 → 开发机 | 通 | 通 |
| 开发机 → 本机 | 通 | 通 |

## 本机工作台

开发机上有一份工作台，数据和 VPS 不是同一份。一键脚本是 `scripts/deploy-local.sh`。

| 路径 | 用途 |
|------|------|
| `/root/working/workerspace` | 程序（`goosefs-api` 和页面） |
| `/root/working/sqlite/workbench.sqlite` | SQLite。部署只同盘改名迁入，不删除 |
| `/agentdrive/Anydev/bollu/share/chat-attachments/qa-chat-session/` | 主聊天附件。文件名是附件 id。元数据仍在 SQLite |
| `/agentdrive/Anydev/bollu/workspace` | 以后新开的工作空间和沙盒都放在这个根路径下 |
| `/agentdrive/Anydev/bollu/workspace/.goosefs-agent/work` | 聊天、草稿、小队和单独 ACP 的工作目录 |
| `~/.goosefs-agent` | 守护进程登录配置、进程号、日志和状态 |
| `workbench-dev.service` | systemd 单元，端口 `8787` |

`DEPLOY_RESET_DB=1` 在这个脚本里会直接退出，不会清库。库还在程序目录、且目标目录没有主库时才迁移；两边都已有主库时中止。
