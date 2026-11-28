type Props = {
  title: string;
  body: string;
  hint?: string;
};

export function PlaceholderCanvas({ title, body, hint }: Props) {
  return (
    <div className="placeholder-canvas">
      <div className="placeholder-panel">
        <h2 className="placeholder-title">{title}</h2>
        <p className="placeholder-body">{body}</p>
        {hint ? <p className="placeholder-hint">{hint}</p> : null}
      </div>
    </div>
  );
}
