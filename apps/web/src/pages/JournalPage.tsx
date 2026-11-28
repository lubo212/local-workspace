import { UI_COPY } from "@goosefs/types";
import { PlaceholderCanvas } from "../components/PlaceholderCanvas";
import { MainHeader } from "../layout/MainHeader";

export function JournalPage() {
  return (
    <>
      <MainHeader items={[{ label: UI_COPY.journal }, { label: "当天池" }]} />
      <div className="page-body is-fill">
        <PlaceholderCanvas
          title={`${UI_COPY.journal} · 当天池`}
          body="随手记：一条 = 一张卡片，当天进当天池。Phase 7 实现录入与按日归档。"
          hint="与任务描述分离；此处仅为壳层路由占位。"
        />
      </div>
    </>
  );
}
