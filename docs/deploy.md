# GooseFS 工作台 · VPS 部署

不要把 SSH 密码写进本文件或 git。

## 远端

| 项 | 值 |
|----|----|
| 主机 | `124.222.242.120` |
| 用户 | `root`（失败再试 `ubuntu`） |
| 页面 | `http://124.222.242.120/` |
| 健康检查 | `http://124.222.242.120/api/v1/health` |
| OpenAPI | `http://124.222.242.120/api/docs` |
| 进程端口 | `8787`（Caddy `:80` 反代；安全组可能拦住直连） |

## 一键命令

Web 在部署机构建，API 在部署机交叉编译成 Linux 二进制再上传。VPS 不安装 Node，也不安装 Rust。

```bash
chmod +x scripts/deploy-vps.sh
DEPLOY_HOST=124.222.242.120 \
DEPLOY_USER=root \
DEPLOY_PASS='***' \
./scripts/deploy-vps.sh
```

默认保留 `/var/lib/goosefs/workbench.sqlite`。只有显式 `DEPLOY_RESET_DB=1` 才清库。

这个包只包含 Web 静态页和 Rust API。浏览器和以后的安卓都访问上面的 `/api/v1`。

## 机上路径

| 路径 | 用途 |
|------|------|
| `/opt/goosefs/goosefs-api` | Rust API 二进制 |
| `/opt/goosefs/apps/web/dist` | 前端页面 |
| `/var/lib/goosefs/workbench.sqlite` | SQLite 真相源 |
| `/etc/systemd/system/goosefs.service` | 服务单元 |
| `/etc/caddy/Caddyfile` | `:80` 反代（若启用） |

## 开发机本机

程序和库分开。一键脚本是 `scripts/deploy-local.sh`，在开发机上执行，不走 SSH。

| 路径 | 用途 |
|------|------|
| `/root/working/workerspace/goosefs-api` | Rust API 二进制 |
| `/root/working/workerspace/apps/web/dist` | 前端页面 |
| `/root/working/sqlite/workbench.sqlite` | SQLite（含 `-wal`、`-shm` 和备份） |
| `/etc/systemd/system/workbench-dev.service` | 服务单元 |

```bash
./scripts/deploy-local.sh
```

脚本不删除任何 sqlite。`DEPLOY_RESET_DB=1` 会直接退出，不改动文件。库还在程序目录、且 `/root/working/sqlite` 没有主库时，同盘改名迁过去。两边都已有主库时中止，不覆盖。先编译成功再停 `workbench-dev`；失败时把库移回去并拉起原来的服务。
