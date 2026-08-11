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

After switching the release symlink, deployment verifies that `/api/snapshot` reports restored v3 and healthy PostgreSQL-backed persistence. A failed verification restores the previous release symlink.

## Invite-only authentication

Authentication stays disabled in development so the existing local console remains usable. A production deployment must use the invite-only OIDC flow; it will refuse to start unless all of the following environment variables are configured in `/etc/alphapulse-okx.env`:

- `ALPHAPULSE_ENV=production`
- `ALPHAPULSE_AUTH_MODE=oidc`
- `ALPHAPULSE_PUBLIC_BASE_URL=https://<your-domain>`
- `ALPHAPULSE_OIDC_ISSUER=https://<identity-provider>`
- `ALPHAPULSE_OIDC_CLIENT_ID` and `ALPHAPULSE_OIDC_CLIENT_SECRET`
- `ALPHAPULSE_OIDC_CALLBACK_URL=https://<your-domain>/auth/callback`

The application origin and callback origin must match and both must use HTTPS. Do not enable OIDC against a bare IP over HTTP. Nginx must proxy `/auth/` in addition to `/api/` and `/ws`; the supplied configuration already falls back to the single-page app only after those backend paths.

When OIDC is enabled, the browser first calls `/api/auth/status`, restores a session through `/api/bootstrap`, and otherwise shows the `XXXX-XXXX-XXXX-XXXX` invitation entry. The invitation exchange creates only an opaque short-lived server-side handle; the raw code is neither put in a URL nor stored in browser storage. Existing users can use `/auth/login` directly.

Generate the one-time initial owner invitation only from the server's administration command and treat the printed code as a secret. It is intentionally not written into configuration, logs, or the repository.

Do not store server passwords, private keys, database credentials, or API keys in the repository.
