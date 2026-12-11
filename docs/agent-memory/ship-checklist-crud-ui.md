# 工作流：CRUD / Plane-like UI 上线前清单

**何时用：** 合 main，或部署到用户会填真实数据的环境之前。

**结果：** 勾完才能说「可测」或「已上线」。没勾的项写成 blocker，或记成跟踪任务。

原则正文见 [ship-gates-plane-like.md](ship-gates-plane-like.md)。偏好见 [preferences.md](preferences.md)。

## 步骤

1. 打开 [ship-gates-plane-like.md](ship-gates-plane-like.md)，确认本任务适用。不适用就在交付说明里写明原因。
2. 填 **Plane（或参考产品）对照表**，至少包括：日期、创建、整卡、优先级、删除、标签。每行三列：参考行为、本实现、差异可否接受。
3. 手测（不要只看健康检查）：
   - 空着必填项点确定 → 有提示，并且焦点落在该字段
   - 非法日期组合（到期早于开始）→ 界面和 API 都拦住
   - 新建实体 → 侧栏或列表立刻出现
   - 删除实体 → 列表更新
   - 抽屉里的标签和 chip → 真的点得中
   - 文案与偏好一致；日记按日聚合，作曲区尺寸可接受
   - 优先级看得见中文，不只是图标
4. 部署脚本：确认默认保留数据库。VPS 只有显式 `DEPLOY_RESET_DB=1` 可以清 `/var/lib/goosefs/workbench.sqlite`。开发机脚本 `scripts/deploy-local.sh` 不删除 sqlite，遇到 `DEPLOY_RESET_DB=1` 直接退出。
5. 若用户实测后又改出一批：先把新项补进 [ship-gates-plane-like.md](ship-gates-plane-like.md)，再改代码。禁止只修这一次。

## 例外

用户明确说「演示环境可以毁数据」或「只要能跑」时，可以跳过第 4 步，但必须在交付说明里写清楚。
