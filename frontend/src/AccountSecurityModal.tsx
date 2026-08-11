import { useState, type FormEvent } from "react";
import { AtSign, KeyRound, LockKeyhole, ShieldCheck, X } from "lucide-react";

import type { Language } from "./i18n";
import type { AccountSecurity } from "./types";

export function AccountSecurityModal({
  csrfToken,
  language,
  onBindEmail,
  onChangePassword,
  onClose,
  security,
}: {
  csrfToken: string;
  language: Language;
  onBindEmail: (email: string, csrfToken: string) => Promise<AccountSecurity>;
  onChangePassword: (
    currentPassword: string,
    newPassword: string,
    csrfToken: string,
  ) => Promise<AccountSecurity>;
  onClose: () => void;
  security: AccountSecurity;
}) {
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [email, setEmail] = useState(security.email ?? "");
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [emailError, setEmailError] = useState<string | null>(null);
  const [passwordBusy, setPasswordBusy] = useState(false);
  const [emailBusy, setEmailBusy] = useState(false);
  const zh = language === "zh";
  const ja = language === "ja";
  const text = {
    bindEmail: zh ? "绑定邮箱" : ja ? "メールアドレスを登録" : "Bind email",
    close: zh ? "稍后处理" : ja ? "後で行う" : "Later",
    currentPassword: zh ? "当前密码" : ja ? "現在のパスワード" : "Current password",
    email: zh ? "联系邮箱" : ja ? "連絡先メールアドレス" : "Contact email",
    emailHint: zh
      ? "暂未启用邮箱验证；该邮箱暂不用于密码找回。"
      : ja
        ? "メール認証はまだ有効ではありません。このメールアドレスはまだパスワード復旧には使用されません。"
        : "Email verification is not enabled yet, so this address cannot be used for password recovery.",
    emailSaved: zh ? "已绑定，待验证" : ja ? "登録済み、未確認" : "Bound, unverified",
    newPassword: zh ? "新密码" : ja ? "新しいパスワード" : "New password",
    passwordHint: zh ? "至少 12 个字符。" : ja ? "12 文字以上。" : "Use at least 12 characters.",
    savePassword: zh ? "更新密码" : ja ? "パスワードを更新" : "Update password",
    security: zh ? "账户安全" : ja ? "アカウントセキュリティ" : "Account security",
    setup: zh
      ? "首次登录后请更新初始密码，并尽快绑定联系邮箱。"
      : ja
        ? "初回ログイン後に初期パスワードを変更し、連絡先メールアドレスを登録してください。"
        : "Change the bootstrap password after first sign-in and bind a contact email soon.",
    username: zh ? "用户名" : ja ? "ユーザー名" : "Username",
  };

  async function submitPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (newPassword.length < 12) {
      setPasswordError(text.passwordHint);
      return;
    }
    if (newPassword !== confirmation) {
      setPasswordError(zh ? "两次输入的密码不一致。" : ja ? "パスワードが一致しません。" : "Passwords do not match.");
      return;
    }
    setPasswordBusy(true);
    setPasswordError(null);
    try {
      await onChangePassword(currentPassword, newPassword, csrfToken);
      setCurrentPassword("");
      setNewPassword("");
      setConfirmation("");
    } catch (error) {
      setPasswordError(error instanceof Error ? error.message : String(error));
    } finally {
      setPasswordBusy(false);
    }
  }

  async function submitEmail(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setEmailBusy(true);
    setEmailError(null);
    try {
      await onBindEmail(email, csrfToken);
    } catch (error) {
      setEmailError(error instanceof Error ? error.message : String(error));
    } finally {
      setEmailBusy(false);
    }
  }

  return (
    <div className="account-security-backdrop" role="presentation">
      <section aria-labelledby="account-security-title" className="account-security-modal" role="dialog" aria-modal="true">
        <header>
          <div>
            <span className="account-security-icon"><ShieldCheck size={18} /></span>
            <div><h2 id="account-security-title">{text.security}</h2><p>{text.setup}</p></div>
          </div>
          <button aria-label={text.close} className="account-security-close" onClick={onClose} type="button"><X size={18} /></button>
        </header>
        <div className="account-security-identity">
          <span>{text.username}</span>
          <strong>{security.username ?? "-"}</strong>
        </div>
        {security.username ? (
          <form className="account-security-form" onSubmit={submitPassword}>
            <h3>{text.newPassword}</h3>
            <label>
              <span>{text.currentPassword}</span>
              <div><KeyRound size={16} aria-hidden="true" /><input aria-label={text.currentPassword} autoComplete="current-password" onChange={(event) => setCurrentPassword(event.target.value)} type="password" value={currentPassword} /></div>
            </label>
            <label>
              <span>{text.newPassword}</span>
              <div><LockKeyhole size={16} aria-hidden="true" /><input aria-label={text.newPassword} autoComplete="new-password" onChange={(event) => setNewPassword(event.target.value)} type="password" value={newPassword} /></div>
              <small>{text.passwordHint}</small>
            </label>
            <label>
              <span>{zh ? "确认新密码" : ja ? "新しいパスワードを確認" : "Confirm new password"}</span>
              <div><LockKeyhole size={16} aria-hidden="true" /><input aria-label={zh ? "确认新密码" : ja ? "新しいパスワードを確認" : "Confirm new password"} autoComplete="new-password" onChange={(event) => setConfirmation(event.target.value)} type="password" value={confirmation} /></div>
            </label>
            {passwordError ? <p className="account-security-error" role="alert">{passwordError}</p> : null}
            <button disabled={passwordBusy} type="submit">{text.savePassword}</button>
          </form>
        ) : null}
        <form className="account-security-form account-security-email" onSubmit={submitEmail}>
          <h3>{text.email}</h3>
          <label>
            <span>{text.email}</span>
            <div><AtSign size={16} aria-hidden="true" /><input aria-label={text.email} autoComplete="email" onChange={(event) => setEmail(event.target.value)} type="email" value={email} /></div>
            <small>{text.emailHint}</small>
          </label>
          {security.email ? <p className="account-security-email-status">{text.emailSaved}</p> : null}
          {emailError ? <p className="account-security-error" role="alert">{emailError}</p> : null}
          <button disabled={emailBusy || email.trim().length === 0} type="submit">{text.bindEmail}</button>
        </form>
      </section>
    </div>
  );
}
