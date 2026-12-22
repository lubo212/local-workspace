# 语音听写

主聊天、草稿、项目聊天和小队房间共用同一套听写。中文进、中文出，可以夹英文。不做翻译、朗读和语音通话。

## 用法

输入框左侧麦克风开始录音。录音条显示时长和波形。点确认后文字进入草稿，不会自动发送。取消或 Esc 丢掉这次录音。单次最长 60 秒。

识别出错时直接改草稿再发送。发送成功后，后台对比听写原文和终稿，只把改正后的正确词写入预提交。界面不展示词表，也不弹确认。

口令由当前助手执行，工作台聊天页没有词表管理界面：

- 「给我看看待提交的纠偏词表」：看预提交
- 「给我看纠偏词表」：看云上已提交热词
- 「提交纠偏词表」：把预提交合并进账号热词库

热词写入后最长约 60 秒生效。识别请求会打开 `enable_hotword`。预提交为空时，提交不会清空云上已有热词。

## 配置

引擎是司内 `HY-ASR-3-Stream`，走太极网关 `api.taiji.woa.com`。令牌只放服务器：

- 环境变量按顺序读取：`GOOSEFS_TAIJI_TOKEN`、`TAIJI_API_KEY`、`HUNYUAN_API_KEY`、`TAIJI_TOKEN`
- 也可指定 `GOOSEFS_TAIJI_TOKEN_FILE`，或使用开发机文件 `/root/working/sqlite/taiji.token`
- 开发机 systemd 会读 `/root/working/sqlite/goosefs.env`（文件不存在时服务仍能启动）

文件可以是纯令牌一行，也可以是 `GOOSEFS_TAIJI_TOKEN=...`。不要把令牌写进仓库、日志或浏览器。麦克风只在 HTTPS 或 `localhost` / `127.0.0.1` 可用。

模块位置：前端 `apps/web/src/voice/`，后端 `crates/api/src/voice.rs`。