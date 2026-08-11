import { useEffect, useState, type FormEvent } from "react";
import { Check, Copy, KeyRound, RefreshCw, ShieldCheck, UsersRound } from "lucide-react";

import {
  createAdminInvitation,
  fetchAdminInvitations,
  fetchAdminUsers,
} from "./api";
import type {
  AdminInvitationSummary,
  AdminUserSummary,
} from "./types";
import type { Language } from "./i18n";

type PageCopy = {
  account: string;
  codeHint: string;
  copy: string;
  copied: string;
  create: string;
  created: string;
  email: string;
  emailBound: string;
  emailMissing: string;
  emailUnverified: string;
  emailVerified: string;
  expiry: string;
  expiryDays: (days: number) => string;
  invitation: string;
  invitationCode: string;
  invitations: string;
  lastLogin: string;
  noInvitations: string;
  noUsers: string;
  privacy: string;
  refresh: string;
  status: string;
  title: string;
  userCount: (count: number) => string;
  users: string;
};

const copies: Record<Language, PageCopy> = {
  zh: {
    account: "账户",
    codeHint: "邀请码只会在创建成功后展示一次，请立即通过安全渠道发送。",
    copy: "复制",
    copied: "已复制",
    create: "生成邀请码",
    created: "创建时间",
    email: "邮箱状态",
    emailBound: "已绑定",
    emailMissing: "未绑定",
    emailUnverified: "待验证",
    emailVerified: "已验证",
    expiry: "有效期",
    expiryDays: (days) => `${days} 天`,
    invitation: "邀请码",
    invitationCode: "新邀请码",
    invitations: "邀请码记录",
    lastLogin: "最近登录",
    noInvitations: "还没有普通用户邀请码。",
    noUsers: "暂无已注册用户。",
    privacy: "这里只显示账户目录状态。密码、邮箱内容、工作区和交易数据均不会展示或读取。",
    refresh: "刷新",
    status: "状态",
    title: "用户管理",
    userCount: (count) => `已注册用户 ${count}`,
    users: "用户目录",
  },
  en: {
    account: "Account",
    codeHint: "This invitation code is shown only once. Send it through a secure channel now.",
    copy: "Copy",
    copied: "Copied",
    create: "Create invitation",
    created: "Created",
    email: "Email status",
    emailBound: "Bound",
    emailMissing: "Not bound",
    emailUnverified: "Unverified",
    emailVerified: "Verified",
    expiry: "Expires",
    expiryDays: (days) => `${days} days`,
    invitation: "Invitation",
    invitationCode: "New invitation code",
    invitations: "Invitation history",
    lastLogin: "Last sign-in",
    noInvitations: "No standard-user invitations yet.",
    noUsers: "No registered users yet.",
    privacy: "This is an account directory only. Passwords, email contents, workspaces, and trading data are neither displayed nor read here.",
    refresh: "Refresh",
    status: "Status",
    title: "User management",
    userCount: (count) => `${count} registered users`,
    users: "User directory",
  },
  ja: {
    account: "アカウント",
    codeHint: "この招待コードは作成直後に一度だけ表示されます。安全な経路で直ちに送信してください。",
    copy: "コピー",
    copied: "コピーしました",
    create: "招待コードを作成",
    created: "作成日時",
    email: "メール状態",
    emailBound: "登録済み",
    emailMissing: "未登録",
    emailUnverified: "未確認",
    emailVerified: "確認済み",
    expiry: "有効期限",
    expiryDays: (days) => `${days} 日`,
    invitation: "招待コード",
    invitationCode: "新しい招待コード",
    invitations: "招待コード履歴",
    lastLogin: "最終ログイン",
    noInvitations: "通常ユーザー向けの招待コードはまだありません。",
    noUsers: "登録済みのユーザーはいません。",
    privacy: "ここではアカウント一覧の状態のみを表示します。パスワード、メール本文、ワークスペース、取引データは表示も参照もしません。",
    refresh: "更新",
    status: "状態",
    title: "ユーザー管理",
    userCount: (count) => `登録済みユーザー ${count}`,
    users: "ユーザー一覧",
  },
};

const invitationExpiryOptions = [1, 3, 7, 14, 30];

export function AdminUserManagementPage({
  csrfToken,
  language,
}: {
  csrfToken: string;
  language: Language;
}) {
  const copy = copies[language];
  const [users, setUsers] = useState<AdminUserSummary[]>([]);
  const [invitations, setInvitations] = useState<AdminInvitationSummary[]>([]);
  const [expiresInDays, setExpiresInDays] = useState(7);
  const [newCode, setNewCode] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [creating, setCreating] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function load() {
    setLoading(true);
    setError(null);
    try {
      const [nextUsers, nextInvitations] = await Promise.all([
        fetchAdminUsers(),
        fetchAdminInvitations(),
      ]);
      setUsers(nextUsers);
      setInvitations(nextInvitations);
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : String(loadError));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void load();
  }, []);

  async function submitInvitation(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setCreating(true);
    setCopied(false);
    setError(null);
    try {
      const created = await createAdminInvitation(expiresInDays, csrfToken);
      setNewCode(created.code);
      setInvitations((current) => [created.invitation, ...current]);
    } catch (createError) {
      setError(createError instanceof Error ? createError.message : String(createError));
    } finally {
      setCreating(false);
    }
  }

  async function copyInvitationCode() {
    if (!newCode) {
      return;
    }
    try {
      await navigator.clipboard.writeText(newCode);
      setCopied(true);
    } catch (copyError) {
      setError(copyError instanceof Error ? copyError.message : String(copyError));
    }
  }

  return (
    <section className="admin-users-page" data-testid="admin-user-management-page">
      <header className="admin-users-heading">
        <div>
          <span className="admin-users-kicker"><ShieldCheck size={14} aria-hidden="true" /> ADMIN</span>
          <h2>{copy.title}</h2>
          <p>{copy.privacy}</p>
        </div>
        <button className="admin-users-refresh" disabled={loading} onClick={() => void load()} type="button">
          <RefreshCw size={14} aria-hidden="true" />
          {copy.refresh}
        </button>
      </header>

      <section className="admin-invitation-create" aria-labelledby="admin-invitation-create-title">
        <div>
          <span className="admin-section-icon" aria-hidden="true"><KeyRound size={16} /></span>
          <div>
            <h3 id="admin-invitation-create-title">{copy.invitation}</h3>
            <p>{copy.codeHint}</p>
          </div>
        </div>
        <form onSubmit={submitInvitation}>
          <label>
            <span>{copy.expiry}</span>
            <select aria-label={copy.expiry} onChange={(event) => setExpiresInDays(Number(event.target.value))} value={expiresInDays}>
              {invitationExpiryOptions.map((days) => <option key={days} value={days}>{copy.expiryDays(days)}</option>)}
            </select>
          </label>
          <button disabled={creating} type="submit">{copy.create}</button>
        </form>
        {newCode ? (
          <div className="admin-invitation-code" role="status">
            <span>{copy.invitationCode}</span>
            <strong>{newCode}</strong>
            <button aria-label={copy.copy} onClick={() => void copyInvitationCode()} type="button">
              {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
              {copied ? copy.copied : copy.copy}
            </button>
          </div>
        ) : null}
      </section>

      {error ? <p className="admin-users-error" role="alert">{error}</p> : null}
      <div className="admin-users-grid">
        <section className="admin-data-panel" aria-labelledby="admin-users-title">
          <header>
            <div><UsersRound size={16} aria-hidden="true" /><h3 id="admin-users-title">{copy.users}</h3></div>
            <span>{copy.userCount(users.length)}</span>
          </header>
          {loading ? <p className="admin-data-empty">…</p> : users.length === 0 ? <p className="admin-data-empty">{copy.noUsers}</p> : (
            <div className="admin-table-wrap">
              <table>
                <thead><tr><th>{copy.account}</th><th>{copy.email}</th><th>{copy.lastLogin}</th><th>{copy.status}</th></tr></thead>
                <tbody>{users.map((user) => <tr key={user.id}>
                  <td><strong>{user.username ?? user.display_name}</strong>{user.username ? <small>{user.display_name}</small> : null}</td>
                  <td><span className={`admin-email-state ${user.email_bound ? "is-bound" : ""}`}>{user.email_bound ? copy.emailBound : copy.emailMissing}</span>{user.email_bound ? <small>{user.email_verified ? copy.emailVerified : copy.emailUnverified}</small> : null}</td>
                  <td>{formatTime(user.last_login_at_ms, language)}</td>
                  <td><span className={`admin-status admin-status-${user.status}`}>{formatStatus(user.status, language)}</span></td>
                </tr>)}</tbody>
              </table>
            </div>
          )}
        </section>

        <section className="admin-data-panel" aria-labelledby="admin-invitations-title">
          <header>
            <div><KeyRound size={16} aria-hidden="true" /><h3 id="admin-invitations-title">{copy.invitations}</h3></div>
            <span>{invitations.length}</span>
          </header>
          {loading ? <p className="admin-data-empty">…</p> : invitations.length === 0 ? <p className="admin-data-empty">{copy.noInvitations}</p> : (
            <div className="admin-table-wrap">
              <table>
                <thead><tr><th>{copy.status}</th><th>{copy.expiry}</th><th>{copy.created}</th></tr></thead>
                <tbody>{invitations.map((invitation) => <tr key={invitation.id}>
                  <td><span className={`admin-status admin-status-${invitation.status}`}>{formatStatus(invitation.status, language)}</span></td>
                  <td>{formatTime(invitation.expires_at_ms, language)}</td>
                  <td>{formatTime(invitation.created_at_ms, language)}</td>
                </tr>)}</tbody>
              </table>
            </div>
          )}
        </section>
      </div>
    </section>
  );
}

function formatTime(value: number | null, language: Language): string {
  if (!value) {
    return "—";
  }
  const locale = language === "zh" ? "zh-CN" : language === "ja" ? "ja-JP" : "en-US";
  return new Date(value).toLocaleString(locale, {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    year: "numeric",
  });
}

function formatStatus(status: string, language: Language): string {
  const labels: Record<Language, Record<string, string>> = {
    zh: { accepted: "已使用", active: "正常", deleted: "已删除", expired: "已过期", pending: "待使用", revoked: "已撤销", suspended: "已暂停" },
    en: { accepted: "Accepted", active: "Active", deleted: "Deleted", expired: "Expired", pending: "Pending", revoked: "Revoked", suspended: "Suspended" },
    ja: { accepted: "使用済み", active: "有効", deleted: "削除済み", expired: "期限切れ", pending: "未使用", revoked: "無効", suspended: "停止中" },
  };
  return labels[language][status] ?? status;
}
