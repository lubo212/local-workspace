import { UI_COPY } from "@goosefs/types";
import { DEFAULT_WORKSPACE } from "../data/workspace";
import { MainHeader } from "../layout/MainHeader";

export function SettingsPage() {
  return (
    <>
      <MainHeader items={[{ label: UI_COPY.settings }]} />
      <div className="page-body">
        <section className="settings-block">
          <h2 className="settings-title">工作区</h2>
          <p className="settings-row">
            <span className="settings-label">当前</span>
            <span className="settings-value">{DEFAULT_WORKSPACE.name}</span>
          </p>
          <p className="settings-note">
            v1 固定单一默认工作区；不做工作区切换器或多租户。
          </p>
        </section>
        <section className="settings-block">
          <h2 className="settings-title">账号与标签</h2>
          <p className="settings-note">
            账号（account）登录与工作区标签管理将在后续阶段接入。
          </p>
        </section>
        <section className="settings-block">
          <h2 className="settings-title">外观</h2>
          <p className="settings-row">
            <span className="settings-label">主题</span>
            <span className="settings-value">Plane 默认 light · #006399</span>
          </p>
        </section>
      </div>
    </>
  );
}
