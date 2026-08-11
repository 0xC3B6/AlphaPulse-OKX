import { useState, type FormEvent } from "react";
import { ArrowRight, KeyRound, LockKeyhole, Radio, UserRound } from "lucide-react";

import type { Language } from "./i18n";
import { normalizeInvitationCode } from "./InvitationAccessPage";

const invitationCodePattern = /^[ABCDEFGHJKLMNPQRSTUVWXYZ23456789]{4}(?:-[ABCDEFGHJKLMNPQRSTUVWXYZ23456789]{4}){3}$/;
const usernamePattern = /^[a-z][a-z0-9_-]{2,31}$/;

type Mode = "login" | "register";

type Copy = {
  confirmPassword: string;
  continue: string;
  defaultAdmin: string;
  description: string;
  invitation: string;
  invitationHint: string;
  login: string;
  password: string;
  passwordHint: string;
  register: string;
  registerPrompt: string;
  signInPrompt: string;
  title: string;
  username: string;
  usernameHint: string;
};

const copies: Record<Language, Copy> = {
  zh: {
    confirmPassword: "确认密码",
    continue: "继续",
    defaultAdmin: "首次管理员用户名为 admin。",
    description: "使用本地账户登录；首次登录后会提示你修改初始密码并绑定邮箱。",
    invitation: "邀请码",
    invitationHint: "格式：XXXX-XXXX-XXXX-XXXX",
    login: "登录",
    password: "密码",
    passwordHint: "至少 12 个字符。",
    register: "使用邀请码注册",
    registerPrompt: "还没有账户？",
    signInPrompt: "已有账户？",
    title: "进入 Crypto Radar",
    username: "用户名",
    usernameHint: "3-32 位，小写字母、数字、下划线或连字符。",
  },
  en: {
    confirmPassword: "Confirm password",
    continue: "Continue",
    defaultAdmin: "The initial administrator username is admin.",
    description: "Sign in with a local account. First sign-in prompts you to change the bootstrap password and bind an email.",
    invitation: "Invitation code",
    invitationHint: "Format: XXXX-XXXX-XXXX-XXXX",
    login: "Sign in",
    password: "Password",
    passwordHint: "At least 12 characters.",
    register: "Register with invitation",
    registerPrompt: "Need an account?",
    signInPrompt: "Already have an account?",
    title: "Enter Crypto Radar",
    username: "Username",
    usernameHint: "3-32 lowercase letters, numbers, underscores, or hyphens.",
  },
  ja: {
    confirmPassword: "パスワードを確認",
    continue: "続ける",
    defaultAdmin: "初期管理者のユーザー名は admin です。",
    description: "ローカルアカウントでログインします。初回ログイン後に初期パスワードの変更とメールアドレスの登録を案内します。",
    invitation: "招待コード",
    invitationHint: "形式：XXXX-XXXX-XXXX-XXXX",
    login: "ログイン",
    password: "パスワード",
    passwordHint: "12 文字以上。",
    register: "招待コードで登録",
    registerPrompt: "アカウントがありませんか？",
    signInPrompt: "すでにアカウントをお持ちですか？",
    title: "Crypto Radar に入る",
    username: "ユーザー名",
    usernameHint: "3-32 文字。小文字、数字、アンダースコア、ハイフンを使用できます。",
  },
};

export function LocalAccessPage({
  language,
  onLogin,
  onRegister,
}: {
  language: Language;
  onLogin: (username: string, password: string) => Promise<void>;
  onRegister: (invitationCode: string, username: string, password: string) => Promise<void>;
}) {
  const copy = copies[language];
  const [mode, setMode] = useState<Mode>("login");
  const [username, setUsername] = useState("admin");
  const [password, setPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [invitationCode, setInvitationCode] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const normalizedUsername = username.trim().toLowerCase();
    if (!usernamePattern.test(normalizedUsername)) {
      setError(copy.usernameHint);
      return;
    }
    if (mode === "register") {
      if (!invitationCodePattern.test(invitationCode)) {
        setError(copy.invitationHint);
        return;
      }
      if (password.length < 12) {
        setError(copy.passwordHint);
        return;
      }
      if (password !== confirmation) {
        setError(language === "zh" ? "两次输入的密码不一致。" : language === "ja" ? "パスワードが一致しません。" : "Passwords do not match.");
        return;
      }
    }
    setError(null);
    setSubmitting(true);
    try {
      if (mode === "login") {
        await onLogin(normalizedUsername, password);
      } else {
        await onRegister(invitationCode, normalizedUsername, password);
      }
    } catch (submitError) {
      setError(submitError instanceof Error ? submitError.message : String(submitError));
      setSubmitting(false);
    }
  }

  function switchMode(next: Mode) {
    setMode(next);
    setError(null);
    setPassword("");
    setConfirmation("");
    if (next === "register" && username === "admin") {
      setUsername("");
    }
  }

  return (
    <main className="local-access-page" data-testid="local-access-page">
      <section className="local-access-card" aria-labelledby="local-access-title">
        <div className="invitation-brand" aria-label="Crypto Radar System">
          <span className="invitation-brand-mark" aria-hidden="true"><Radio size={18} /></span>
          <span><strong>CRYPTO</strong><small>RADAR SYSTEM</small></span>
        </div>
        <div className="local-access-copy">
          <span className="local-access-badge">LOCAL ACCOUNT</span>
          <h1 id="local-access-title">{copy.title}</h1>
          <p>{copy.description}</p>
          {mode === "login" ? <small>{copy.defaultAdmin}</small> : null}
        </div>
        <form className="local-access-form" onSubmit={submit}>
          {mode === "register" ? (
            <label htmlFor="local-invitation-code">
              <span>{copy.invitation}</span>
              <div className="local-access-input-wrap">
                <KeyRound size={18} aria-hidden="true" />
                <input
                  aria-label={copy.invitation}
                  autoCapitalize="characters"
                  autoComplete="one-time-code"
                  id="local-invitation-code"
                  maxLength={19}
                  onChange={(event) => {
                    setInvitationCode(normalizeInvitationCode(event.target.value));
                    setError(null);
                  }}
                  placeholder="XXXX-XXXX-XXXX-XXXX"
                  spellCheck={false}
                  value={invitationCode}
                />
              </div>
              <small>{copy.invitationHint}</small>
            </label>
          ) : null}
          <label htmlFor="local-username">
            <span>{copy.username}</span>
            <div className="local-access-input-wrap">
              <UserRound size={18} aria-hidden="true" />
              <input
                aria-label={copy.username}
                autoCapitalize="none"
                autoComplete="username"
                id="local-username"
                maxLength={32}
                onChange={(event) => {
                  setUsername(event.target.value);
                  setError(null);
                }}
                spellCheck={false}
                value={username}
              />
            </div>
            {mode === "register" ? <small>{copy.usernameHint}</small> : null}
          </label>
          <label htmlFor="local-password">
            <span>{copy.password}</span>
            <div className="local-access-input-wrap">
              <LockKeyhole size={18} aria-hidden="true" />
              <input
                aria-label={copy.password}
                autoComplete={mode === "login" ? "current-password" : "new-password"}
                id="local-password"
                onChange={(event) => {
                  setPassword(event.target.value);
                  setError(null);
                }}
                type="password"
                value={password}
              />
            </div>
            {mode === "register" ? <small>{copy.passwordHint}</small> : null}
          </label>
          {mode === "register" ? (
            <label htmlFor="local-password-confirmation">
              <span>{copy.confirmPassword}</span>
              <div className="local-access-input-wrap">
                <LockKeyhole size={18} aria-hidden="true" />
                <input
                  aria-label={copy.confirmPassword}
                  autoComplete="new-password"
                  id="local-password-confirmation"
                  onChange={(event) => {
                    setConfirmation(event.target.value);
                    setError(null);
                  }}
                  type="password"
                  value={confirmation}
                />
              </div>
            </label>
          ) : null}
          {error ? <p className="invitation-error" role="alert">{error}</p> : null}
          <button className="local-access-submit" disabled={submitting} type="submit">
            {mode === "login" ? copy.login : copy.continue}
            <ArrowRight size={16} aria-hidden="true" />
          </button>
        </form>
        <p className="local-access-switch">
          {mode === "login" ? copy.registerPrompt : copy.signInPrompt}
          <button onClick={() => switchMode(mode === "login" ? "register" : "login")} type="button">
            {mode === "login" ? copy.register : copy.login}
          </button>
        </p>
      </section>
    </main>
  );
}
