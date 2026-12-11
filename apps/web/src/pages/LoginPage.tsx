import { useState, type FormEvent } from "react";
import { Navigate, useLocation } from "react-router-dom";
import { Alert, BezelButton, BrandLockup, DefaultInput } from "@shadeui/ui";
import { UI_COPY } from "@goosefs/types";
import { useAuth } from "../hooks/useAuth";

export function LoginPage() {
  const { user, loading, login } = useAuth();
  const location = useLocation();
  const from = (location.state as { from?: string } | null)?.from ?? "/";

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
      <form className="login-card" onSubmit={(e) => void onSubmit(e)}>
        <BrandLockup name={UI_COPY.brandWordmark} size="md" />
        <div>
          <h1 className="login-title">{UI_COPY.login}</h1>
          <p className="page-lead">{UI_COPY.productName}</p>
        </div>
        <DefaultInput
          headerLabel={UI_COPY.account}
          showHeaderLabel
          type="text"
          autoComplete="username"
          size="md"
          value={account}
          error={accountInvalid}
          disabled={busy || loading}
          onChange={(e) => {
            setAccount(e.target.value);
            setAccountInvalid(false);
          }}
        />
        <DefaultInput
          headerLabel={UI_COPY.password}
          showHeaderLabel
          type="password"
          autoComplete="current-password"
          size="md"
          value={password}
          error={passwordInvalid}
          disabled={busy || loading}
          onChange={(e) => {
            setPassword(e.target.value);
            setPasswordInvalid(false);
          }}
        />
        {error ? (
          <Alert
            status="error"
            variant="outline"
            size="sm"
            title={error}
            showClose={false}
          />
        ) : null}
        <BezelButton
          type="submit"
          color="slate"
          label={busy ? "登录中…" : UI_COPY.login}
          isLoading={busy || loading}
          disabled={busy || loading}
        />
      </form>
    </div>
  );
}
