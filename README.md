# AlphaPulse-OKX

AlphaPulse-OKX is a local OKX USDT perpetual futures radar for market scanning, signal ranking, macro context, and paper-trade review.

AlphaPulse-OKX 是一个本地运行的 OKX USDT 永续合约雷达，用于行情扫描、机会排序、宏观周期观察和纸面交易复盘。

- **Current version / 当前版本:** `v0.1.3 Optimized front end`
- **Runtime / 运行方式:** local only / 仅本地运行
- **Trading mode / 交易模式:** paper trading only / 仅纸面交易

## Overview / 项目概览

AlphaPulse-OKX connects to OKX public market data, builds a real-time radar for USDT perpetual contracts, and presents short-term signals together with BTC macro-cycle context. The app is designed for observation, review, and decision support. It does not connect to a real OKX account and it does not place exchange orders.

AlphaPulse-OKX 通过 OKX 公开行情数据构建本地实时雷达，覆盖 USDT 永续合约的短周期信号、排序、K 线/FVG 图表和 BTC 大周期背景。它面向观察、复盘和决策辅助，不连接真实 OKX 账户，也不会向交易所下单。

## Highlights / 功能亮点

| Area | English | 中文 |
| --- | --- | --- |
| Radar | Real-time terminal-style market radar with filters, status bar, dense table, selected-symbol detail, and TradingView entry. | 实时终端风格雷达，包含过滤器、状态栏、密集行情表、选中合约详情和 TradingView 入口。 |
| Signals | Tracks short-term price change, trend score, chop score, FVG zones, support/resistance, and trigger reasons. | 跟踪短周期涨跌、趋势分、震荡分、FVG 区域、支撑/阻力和触发原因。 |
| Macro | BTC macro summary on Radar, plus a full Macro page for cycle, valuation, and AHR999 context. | Radar 页展示 BTC 大周期摘要，并提供完整 Macro 页用于周期、估值和 AHR999 分析。 |
| Strategy | Strategy workspace for signal attribution, pattern review, shadow positions, and active paper positions. | Strategy 工作台用于信号归因、形态复盘、影子仓位和纸面持仓观察。 |
| Paper trade | Local paper trading with orders, positions, equity, realized PnL, unrealized PnL, fees, and position history. | 本地纸面交易，支持订单、持仓、权益、已实现/未实现盈亏、手续费和历史仓位。 |
| Review | Review page for equity curve, trade history, performance metrics, and strategy-version comparison. | Review 页用于权益曲线、交易历史、绩效指标和策略版本对比。 |
| UI | Light, Dark, and System themes, plus English/Chinese switching through compact controls. | 支持 Light、Dark、System 主题，以及紧凑的中英文切换控件。 |
| User access | Local username/password login, invite-only registration, workspace-scoped paper data, and CSRF-protected sessions. | 本地用户名密码登录、邀请码注册、工作空间级模拟数据与 CSRF 保护会话。 |

## Pages / 页面

| Page | Purpose | 说明 |
| --- | --- | --- |
| Monitor / Radar | Main real-time radar console for scanning, sorting, filtering, charting, and symbol detail. | 主雷达控制台，用于扫描、排序、过滤、看图和查看合约详情。 |
| Macro | BTC cycle, valuation, AHR999, and macro permission context. | BTC 周期、估值、AHR999 和宏观许可状态。 |
| Strategy | Signal attribution, pattern statistics, strategy insights, and active/shadow positions. | 信号归因、形态统计、策略洞察、真实纸面仓位和影子仓位。 |
| Trade | Paper order entry, open positions, and local account state. | 纸面下单、持仓管理和本地账户状态。 |
| Review | Paper-trade performance, closed positions, equity/PnL curve, and strategy comparison. | 纸面交易表现、已平仓记录、权益/盈亏曲线和策略对比。 |
| User management | Platform-admin-only invitation creation and account-directory status; it never exposes passwords, email contents, workspaces, or trading data. | 仅平台管理员可用的邀请码创建和账户目录状态；不会暴露密码、邮箱内容、工作空间或交易数据。 |

## What It Does Not Do / 边界说明

- It does not read an OKX account. / 不读取 OKX 账户。
- It does not require an OKX API key. / 不需要 OKX API Key。
- It does not place, close, or automate real exchange orders. / 不会真实开仓、平仓或自动交易。
- It is not financial advice. Signals are for observation and review only. / 不提供投资建议，所有信号仅用于辅助观察和复盘。
- Paper-trading state is local runtime state, not an exchange-side account. / 纸面交易状态是本地运行态，不是交易所账户状态。

## Invite-only access / 邀请制访问

Development keeps authentication disabled for local radar work. The current production path is local username/password login: deployment config seeds the one-time `admin` bootstrap password, the first login prompts that user to change it, and new users register with a `XXXX-XXXX-XXXX-XXXX` invitation plus their own username/password. OIDC remains an optional alternative mode.

开发环境默认关闭认证，便于本地调试雷达。当前生产路径是本地用户名密码登录：部署配置只提供一次性的 `admin` 初始密码，首次登录会提示修改；新用户凭 `XXXX-XXXX-XXXX-XXXX` 邀请码自行设置用户名和密码。OIDC 仍保留为可选替代模式。

Users can bind a contact email after login, but email verification and password recovery are deliberately not enabled yet. The UI marks the address as unverified and does not treat it as a recovery channel.

登录后可以绑定联系邮箱，但当前刻意不启用邮箱验证码或密码找回；界面会明确标记该邮箱为“未验证”，不会把它当成找回凭据。

The `admin` account has a **User management** item after sign-in. It creates ordinary invitation codes with a selected 1–30 day lifetime (7 days by default), reveals each code exactly once, and lists only basic account state. The directory deliberately omits password material, email contents, workspace state, and all paper-trading data.

`admin` 登录后会出现“用户管理”。它可以创建有效期 1–30 天（默认 7 天）的普通邀请码，每个明文邀请码只在创建成功时展示一次；用户目录只显示基础账户状态，刻意不显示密码材料、邮箱内容、工作空间状态或任何模拟交易数据。

Local production authentication requires HTTPS and a strong `ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD` stored outside the repository. A bare HTTP IP address cannot retain the Secure session cookie and must not be used for this mode.

本地账号的生产认证必须使用 HTTPS，并将高强度 `ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD` 保存在仓库外。裸 IP 的 HTTP 页面无法保存 Secure 会话 Cookie，不能用于此模式。

Once authentication is enabled, API and WebSocket requests derive their workspace from the session rather than from a browser-provided workspace ID. Market data stays shared, while paper accounts, strategy runs, and their event streams use the signed-in workspace runtime.

启用认证后，API 和 WebSocket 会从会话推导工作空间，而不接受浏览器提供的工作空间 ID。行情数据仍共享；模拟账户、策略运行与事件流则绑定到已登录的工作空间运行时。

## Tech Stack / 技术栈

| Layer | Stack |
| --- | --- |
| Backend | Rust, Axum, Tokio, OKX public REST/WebSocket market data |
| Frontend | React, TypeScript, Vite, Lightweight Charts, Recharts, Tailwind CSS, lucide-react |
| Runtime | Backend on `127.0.0.1:8787`, frontend on `127.0.0.1:5173` |
| Data | OKX public market data, optional Coinglass macro valuation data |

## Quick Start / 快速开始

Requirements / 依赖：

- Rust stable toolchain / Rust stable 工具链
- Node.js current LTS and npm / Node.js 当前 LTS 与 npm
- Network access to OKX public market data / 可访问 OKX 公开行情数据

Optional macro valuation data uses `COINGLASS_API_KEY`. The app can run without it, but some external valuation metrics may be unavailable.

宏观估值数据可选使用 `COINGLASS_API_KEY`。不配置也可以运行，只是部分外部估值指标可能不可用。

```bash
cp .env.example .env.local
```

Start the backend / 启动后端：

```bash
cargo run -p alphapulse_okx_backend
```

Start the frontend / 启动前端：

```bash
cd frontend
npm ci
npm run dev
```

Open / 打开：

```text
http://127.0.0.1:5173
```

## API / 本地接口

The backend listens on `http://127.0.0.1:8787`.

后端默认监听 `http://127.0.0.1:8787`。

| Method | Endpoint | Purpose / 用途 |
| --- | --- | --- |
| `GET` | `/api/health` | Health check / 健康检查 |
| `GET` | `/api/auth/status` | Authentication mode for the browser entry / 浏览器入口认证模式 |
| `GET` | `/api/bootstrap` | Authenticated user, workspace, permissions, and CSRF token / 已登录用户、工作空间、权限与 CSRF 令牌 |
| `POST` | `/api/auth/login` | Local username/password login / 本地用户名密码登录 |
| `POST` | `/api/auth/register` | Invite-only local account registration / 邀请码本地账号注册 |
| `POST` | `/api/auth/invitations/redeem` | Prepare an invitation-backed login / 准备邀请码登录 |
| `POST` | `/api/auth/logout` | Revoke the current session with CSRF / 通过 CSRF 撤销当前会话 |
| `PUT` | `/api/account/password` | Rotate local password and session / 修改本地密码并轮换会话 |
| `PUT` | `/api/account/email` | Bind an unverified contact email / 绑定未验证联系邮箱 |
| `GET` | `/api/admin/users` | Platform-admin account directory without private data / 仅平台管理员可见的非私密账户目录 |
| `GET` | `/api/admin/invitations` | Platform-admin invitation status history without raw codes / 仅平台管理员可见的无明文邀请码状态记录 |
| `POST` | `/api/admin/invitations` | Create and return a one-time raw invitation code with CSRF / 通过 CSRF 创建并一次性返回明文邀请码 |
| `GET` | `/api/snapshot` | Radar snapshot / 雷达快照 |
| `GET` | `/api/macro/btc` | BTC macro data / BTC 宏观数据 |
| `GET` | `/api/symbols/:inst_id/chart?timeframe=m15&limit=180&filled=true` | Symbol chart candles and FVG data / 合约 K 线与 FVG 数据 |
| `GET` | `/api/paper` | Paper account state / 纸面账户状态 |
| `POST` | `/api/paper/orders` | Submit a paper order / 提交纸面订单 |
| `POST` | `/api/paper/positions/:inst_id/close` | Close a paper position / 平纸面仓位 |
| `GET` | `/ws` | Realtime WebSocket stream / 实时 WebSocket 数据流 |

## Verification / 验证

Backend / 后端：

```bash
cargo test -p alphapulse_okx_backend
cargo check -p alphapulse_okx_backend
```

Frontend / 前端：

```bash
cd frontend
npm run lint
npm test
npm run build
```

## Project Layout / 目录结构

```text
.
├── backend/              # Rust backend and OKX market-data scanner
├── frontend/             # React/Vite frontend app
├── docs/superpowers/     # Planning and implementation notes
├── .env.example          # Optional local environment example
├── Cargo.toml            # Rust workspace
└── README.md
```

## Release Notes / 版本说明

### `v0.1.3 Optimized front end`

- Reworked the radar into a compact terminal-style interface aligned with the Radar color system.
- Added denser controls for theme and language switching.
- Improved market metric layout so price/change values stay inside their panels.
- Added strategy and review surfaces for signal analysis and paper-trade review.
- Updated documentation into a bilingual GitHub-style README.

### 中文说明

- 将 Radar 优化为更紧凑的终端风格界面，并统一颜色风格。
- 将主题和语言切换改为更紧凑的控制方式。
- 修复 Market 指标区域的字体和数值溢出问题。
- 增加 Strategy 和 Review 相关能力，用于信号分析和纸面交易复盘。
- 将 README 更新为中英文双语 GitHub 项目说明。

## License / 许可证

No license file is currently included. Add a license before distributing or reusing this project outside the repository owner's intended scope.

当前仓库尚未包含 LICENSE 文件。若要对外分发或复用，请先补充许可证。
