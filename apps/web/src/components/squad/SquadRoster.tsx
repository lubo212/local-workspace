import type { SquadRoster as SquadRosterDto } from "@goosefs/types";
import { rosterStatusLabel } from "./squadRoomModel";

type Props = {
  roster: SquadRosterDto;
  compact?: boolean;
};

function PersonRow({
  name,
  role,
  status,
  lead,
}: {
  name: string;
  role: string;
  status: SquadRosterDto["pm"]["status"];
  lead?: boolean;
}) {
  return (
    <li className={lead ? "squad-roster-person is-pm" : "squad-roster-person"}>
      <span className="squad-roster-avatar" aria-hidden>
        {name.slice(0, 1)}
      </span>
      <span className="squad-roster-meta">
        <span className="squad-roster-name">{name}</span>
        <span className="squad-roster-role">{role}</span>
      </span>
      <span className={`squad-roster-status is-${status}`}>{rosterStatusLabel(status)}</span>
    </li>
  );
}

export default function SquadRoster({ roster, compact }: Props) {
  return (
    <aside className={compact ? "squad-roster is-compact" : "squad-roster"} aria-label="名册">
      <h2>名册</h2>
      {compact ? null : (
        <p className="squad-roster-hint">只展示当前房间里的 PM 和成员。拉人和移出由 PM 处理。</p>
      )}
      <ul className="squad-roster-list">
        <PersonRow name={roster.pm.name} role={roster.pm.role || "PM"} status={roster.pm.status} lead />
        {roster.members.map((member) => (
          <PersonRow
            key={member.agentId || member.name}
            name={member.name}
            role={member.role || "成员"}
            status={member.status}
          />
        ))}
      </ul>
      {roster.members.length === 0 ? <p className="squad-roster-empty">还没有成员。需要加人时告诉 PM。</p> : null}
    </aside>
  );
}
