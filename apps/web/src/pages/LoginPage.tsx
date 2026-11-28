import { useState, type FormEvent } from "react";
import { Navigate, useLocation } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";
import { useAuth } from "../hooks/useAuth";

export function LoginPage() {
  const { user, loading, login } = useAuth();
  const location = useLocation();
  const from =
    (location.state as { from?: string } | null)?.from ?? "/";

  const [account, setAccount] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [accountInvalid, setAccountInvalid] = useState(false);
  const [passwordInvalid, setPasswordInvalid] = useState(false);

  if (!loading && user) {
    return <Navigate to={from} replace />;
  }

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const a = account.trim();
    const p = password;
    let ok = true;
    if (!a) {
      setAccountInvalid(true);
      ok = false;
    } else {
      setAccountInvalid(false);
    }
    if (!p) {
      setPasswordInvalid(true);
      ok = false;
    } else {
      setPasswordInvalid(false);
    }
    if (!ok) {
      setError("请填写账号和密码");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await login(a, p);
    } catch (err) {
      setError(err instanceof Error ? err.message : "登录失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="login-page">
      <div className="login-card">
        <div className="login-brand">
          <span className="brand-mark" aria-hidden>
            G
          </span>
          <div>
            <div className="brand-wordmark">{UI_COPY.brandWordmark}</div>
            <div className="brand-sub">{UI_COPY.productName}</div>
          </div>
        </div>
        <h1 className="login-title">{UI_COPY.login}</h1>
        <form className="login-form" onSubmit={(e) => void onSubmit(e)}>
          <label className="login-field">
            <span>{UI_COPY.account}</span>
            <input
              type="text"
              autoComplete="username"
              value={account}
              onChange={(e) => {
                setAccount(e.target.value);
                setAccountInvalid(false);
              }}
              className={accountInvalid ? "is-invalid" : undefined}
              disabled={busy || loading}
            />
          </label>
          <label className="login-field">
            <span>{UI_COPY.password}</span>
            <input
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(e) => {
                setPassword(e.target.value);
                setPasswordInvalid(false);
              }}
              className={passwordInvalid ? "is-invalid" : undefined}
              disabled={busy || loading}
            />
          </label>
          {error ? <p className="page-error">{error}</p> : null}
          <button type="submit" className="login-submit" disabled={busy || loading}>
            {busy ? "登录中…" : UI_COPY.login}
          </button>
        </form>
      </div>
    </div>
  );
}
