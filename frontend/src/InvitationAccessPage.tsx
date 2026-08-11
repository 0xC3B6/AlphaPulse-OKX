import { useState, type FormEvent } from "react";
import { ArrowRight, KeyRound, Radio, ShieldCheck } from "lucide-react";
import type { Language } from "./i18n";

const invitationAlphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const invitationCodePattern = /^[ABCDEFGHJKLMNPQRSTUVWXYZ23456789]{4}(?:-[ABCDEFGHJKLMNPQRSTUVWXYZ23456789]{4}){3}$/;

type InvitationCopy = {
  badge: string;
  button: string;
  description: string;
  existingAccount: string;
  formatError: string;
  formatHint: string;
  identityHint: string;
  inputLabel: string;
  login: string;
  securityHint: string;
  title: string;
};

const copies: Record<Language, InvitationCopy> = {
  zh: {
    badge: "INVITE-ONLY ACCESS",
    button: "使用邀请码继续",
    description: "这是受邀内测入口。无需站内邮箱验证，输入邀请码后继续完成身份识别。",
    existingAccount: "已有账户？",
    formatError: "请输入完整的邀请码，格式为 XXXX-XXXX-XXXX-XXXX。",
    formatHint: "格式：XXXX-XXXX-XXXX-XXXX，仅使用字母和数字。",
    identityHint: "下一步会跳转到已配置的身份提供方，完成安全登录。",
    inputLabel: "邀请码",
    login: "直接登录",
    securityHint: "邀请码不会保存到浏览器本地存储。",
    title: "进入 Crypto Radar",
  },
  en: {
    badge: "INVITE-ONLY ACCESS",
    button: "Continue with invitation",
    description:
      "This beta is invite-only. No in-app email verification is required; enter an invitation code to continue.",
    existingAccount: "Already have an account?",
    formatError: "Enter a complete invitation code in XXXX-XXXX-XXXX-XXXX format.",
    formatHint: "Format: XXXX-XXXX-XXXX-XXXX, letters and numbers only.",
    identityHint: "You will continue with the configured identity provider for secure sign-in.",
    inputLabel: "Invitation code",
    login: "Log in",
    securityHint: "The invitation code is not stored in browser storage.",
    title: "Enter Crypto Radar",
  },
  ja: {
    badge: "INVITE-ONLY ACCESS",
    button: "招待コードで続ける",
    description:
      "招待制ベータの入口です。アプリ内のメール認証は不要で、招待コードを入力して続行できます。",
    existingAccount: "すでにアカウントをお持ちですか？",
    formatError: "XXXX-XXXX-XXXX-XXXX 形式の完全な招待コードを入力してください。",
    formatHint: "形式：XXXX-XXXX-XXXX-XXXX。英字と数字のみ使用します。",
    identityHint: "次の画面で、設定済みの認証プロバイダーによる安全なサインインを行います。",
    inputLabel: "招待コード",
    login: "ログイン",
    securityHint: "招待コードはブラウザーのローカルストレージに保存されません。",
    title: "Crypto Radar に入る",
  },
};

export function InvitationAccessPage({
  language,
  onLogin,
  onSubmit,
}: {
  language: Language;
  onLogin: () => void;
  onSubmit: (invitationCode: string) => Promise<void>;
}) {
  const copy = copies[language];
  const [invitationCode, setInvitationCode] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!invitationCodePattern.test(invitationCode)) {
      setError(copy.formatError);
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      await onSubmit(invitationCode);
    } catch (submitError) {
      setError(submitError instanceof Error ? submitError.message : String(submitError));
      setSubmitting(false);
    }
  }

  return (
    <main className="invitation-access-page" data-testid="invitation-access-page">
      <section className="invitation-access-card" aria-labelledby="invitation-access-title">
        <div className="invitation-brand" aria-label="Crypto Radar System">
          <span className="invitation-brand-mark" aria-hidden="true">
            <Radio size={18} />
          </span>
          <span>
            <strong>CRYPTO</strong>
            <small>RADAR SYSTEM</small>
          </span>
        </div>
        <div className="invitation-copy">
          <span className="invitation-badge">
            <ShieldCheck size={14} aria-hidden="true" />
            {copy.badge}
          </span>
          <h1 id="invitation-access-title">{copy.title}</h1>
          <p>{copy.description}</p>
        </div>
        <form className="invitation-form" onSubmit={submit}>
          <label htmlFor="invitation-code">
            <span>{copy.inputLabel}</span>
            <div className="invitation-input-wrap">
              <KeyRound size={18} aria-hidden="true" />
              <input
                aria-label={copy.inputLabel}
                autoCapitalize="characters"
                autoComplete="one-time-code"
                id="invitation-code"
                inputMode="text"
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
            <small>{copy.formatHint}</small>
          </label>
          {error ? <p className="invitation-error" role="alert">{error}</p> : null}
          <button className="invitation-submit" disabled={submitting} type="submit">
            {copy.button}
            <ArrowRight size={16} aria-hidden="true" />
          </button>
        </form>
        <div className="invitation-notes">
          <p>{copy.identityHint}</p>
          <p>{copy.securityHint}</p>
          <p className="invitation-existing-account">
            {copy.existingAccount}
            <button onClick={onLogin} type="button">{copy.login}</button>
          </p>
        </div>
      </section>
    </main>
  );
}

export function normalizeInvitationCode(value: string): string {
  const compact = Array.from(value.toUpperCase())
    .filter((character) => invitationAlphabet.includes(character))
    .slice(0, 16)
    .join("");
  return compact.match(/.{1,4}/g)?.join("-") ?? "";
}
