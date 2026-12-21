import { useState } from "react";
import { ChevronDown } from "lucide-react";
import type { ChatEventDto } from "@goosefs/types";

function firstLine(text: string, max: number): string {
  const line = text
    .split("\n")
    .map((item) => item.trim())
    .find(Boolean) ?? "";
  if (line.length <= max) return line;
  return `${line.slice(0, max)}…`;
}

function hasMore(text: string, max: number): boolean {
  const trimmed = text.trim();
  return trimmed.includes("\n") || trimmed.length > max;
}

function stepLabel(event: ChatEventDto): string {
  if (event.kind === "thinking" || event.kind === "error") {
    return firstLine(event.content, 72) || (event.kind === "error" ? "出错" : "思考");
  }
  const name = event.tool?.trim() || (event.kind === "tool_result" ? "结果" : "工具");
  const summary = firstLine(event.content, 48);
  return summary ? `${name} · ${summary}` : name;
}

export default function ProcessFold({ events, running }: { events: ChatEventDto[]; running: boolean }) {
  const [openOverride, setOpenOverride] = useState<boolean>();
  const [expanded, setExpanded] = useState<Record<number, boolean>>({});
  const open = openOverride ?? running;
  return (
    <div className="qa-process">
      <button
        type="button"
        className="qa-process-toggle"
        aria-expanded={open}
        onClick={() => setOpenOverride(!open)}
      >
        <ChevronDown size={14} aria-hidden className={open ? undefined : "is-collapsed"} />
        <span>{running ? "思考与工具 · 实时" : "思考与工具"}</span>
      </button>
      {open ? (
        <div className="qa-process-body">
          {events.map((event) => {
            const more = event.kind === "thinking"
              ? !running && hasMore(event.content, 160)
              : event.kind !== "tool_use" && hasMore(event.content, 80);
            const shown = expanded[event.seq] || !more;
            return (
              <div key={event.seq} className="qa-process-item">
                {event.kind === "thinking" ? (
                  <p className="qa-process-thinking">{shown ? event.content.trim() : firstLine(event.content, 160)}</p>
                ) : (
                  <p className={event.kind === "error" ? "qa-process-tool is-error" : "qa-process-tool"}>
                    {shown && event.kind !== "tool_use" ? event.content.trim() || stepLabel(event) : stepLabel(event)}
                  </p>
                )}
                {more ? (
                  <button
                    type="button"
                    className="qa-process-more"
                    onClick={() => setExpanded((current) => ({ ...current, [event.seq]: !current[event.seq] }))}
                  >
                    {expanded[event.seq] ? "收起" : "展开"}
                  </button>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
