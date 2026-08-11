# Deployment

`.github/workflows/deploy.yml` builds and tests the Rust backend and Vite frontend, packages both backend binaries, and deploys through SSH.

Required GitHub repository secrets:

- `DEPLOY_HOST`: server IP or hostname.
- `DEPLOY_PORT`: SSH port, usually `22`.
- `DEPLOY_USER`: SSH user, currently expected to be `root` because the installer provisions system services.
- `DEPLOY_SSH_KEY_B64`: base64-encoded private SSH key whose public key is authorized on the server.

The manual `reset_strategy_state` input defaults to `false`. Set it to `true` only for the one-time restored-v3 cutover (or another deliberate destructive reset). The installer first exports and verifies v3/v4 strategy rows, then atomically replaces them with a fresh restored-v3 checkpoint. Ordinary deployments preserve all PostgreSQL history.

The installer provisions PostgreSQL and Redis when needed. It creates `/etc/alphapulse-okx.env` with an owner-only generated database credential when no database URL exists. PostgreSQL is the source of truth; Redis is a rebuildable live-snapshot cache.

Deployed layout:

- Backend: `/opt/alphapulse-okx/current/bin/alphapulse_okx_backend`
- Administration CLI: `/opt/alphapulse-okx/current/bin/strategy_admin`
- Frontend: `/opt/alphapulse-okx/current/frontend`
- Verified backups: `/opt/alphapulse-okx/backups`
- Backend service: `alphapulse-okx`
- Environment file: `/etc/alphapulse-okx.env`

After switching the release symlink, an authentication-disabled development-style deployment verifies the restored-v3 snapshot and PostgreSQL-backed persistence. An authenticated deployment verifies the public `/api/health` endpoint instead, because `/api/snapshot` is intentionally private. A failed verification restores the previous release symlink.

## Invite-only authentication

Authentication stays disabled in development so the existing local console remains usable. The current production path is invite-only local accounts. Before deployment, configure the following in `/etc/alphapulse-okx.env` using a real HTTPS domain:

- `ALPHAPULSE_ENV=production`
- `ALPHAPULSE_AUTH_MODE=local`
- `ALPHAPULSE_PUBLIC_BASE_URL=https://<your-domain>`
- `ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD=<a unique 12+ character secret>`

The bootstrap secret creates the initial `admin` account only when no local `admin` credential exists. The first login must change that password. Never commit, print in CI output, or paste the bootstrap secret into an issue or chat. The supplied Nginx file proxies application paths, but TLS certificate issuance and domain configuration are an operator prerequisite; do not enable local authentication on a bare IP over HTTP.

The browser first calls `/api/auth/status`, restores an existing session through `/api/bootstrap`, and otherwise shows the local login page. The default user is `admin`; new users enter a `XXXX-XXXX-XXXX-XXXX` invitation and choose their own username and password. Session cookies are opaque, HttpOnly, Secure, and server-managed. Password rotation revokes existing sessions and creates a fresh one.

After login, a user may bind a contact email. Email verification and password recovery are intentionally not enabled yet, so the address remains marked unverified and must not be used as a recovery factor.

OIDC remains available as an alternative `ALPHAPULSE_AUTH_MODE=oidc`; in that case configure the previous OIDC issuer, client, secret, and callback variables with matching HTTPS origins.

After the initial `admin` sign-in, use **User management** in the console to create ordinary invitation codes. It permits a 1–30 day lifetime (default 7), returns the raw code only once, and records only a hash. Treat that visible code as a secret and send it through a secure channel. `strategy_admin create-invitation --expires-at-ms <unix-ms>` remains an operator break-glass alternative; neither flow writes the raw code to configuration, logs, or the repository. `create-bootstrap-invitation` remains only for the legacy-workspace claim path and is not how ordinary users are invited.

Do not store server passwords, private keys, database credentials, or API keys in the repository.
