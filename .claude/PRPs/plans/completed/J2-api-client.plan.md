# Plan: J2 typed API client + live state

- **Card**: J2 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J2-api-client`
- **Builds on**: J1 (scaffold), A3 (token), A4 (events), D2 (queue topic), L1 (layout v2)

## Goal

What J3 to J8 read the daemon through: types that can't drift from `openapi.yaml`, one small
client with clear errors, and one store that loads once and then follows the events.

## Steps

1. **Claim**: J2 row `in-progress` with the branch, first commit of the PR.
2. **Types**: `openapi-typescript` (MIT, build tool only) writes `src/api/schema.d.ts` from
   `crates/daemon/openapi.yaml`. `npm run api:types` writes it, `npm run api:check` fails when
   it is stale. The UI job runs the check, and also runs when only `openapi.yaml` changes,
   because that is what makes the file stale. `make ui-types` does the same from the repository root.
3. **Spec additions**: schemas for what each event carries (today `Event.data` is just
   "object"), and `required` where the daemon always sends a field the store reads. Checked
   against a running daemon.
4. **Client** (`client.ts`): typed `get`, `post`, `delete` over `fetch`; bearer token; timeout;
   one `ApiError` with a kind the UI can act on (unreachable, timeout, unauthorized, http,
   not-a-daemon) and the daemon's own message.
5. **Connection** (`connection.ts`): turn what someone types into the API address, keep the
   address and token on this device.
6. **Events** (`events.ts`): the WebSocket: token as a subprotocol, topics, 45 s silence means
   dead, reconnect with backoff and jitter. Browsers hide why an upgrade failed, so a failed one
   asks `GET /status`: 401 stops retrying and reports the token.
7. **Store** (`store.ts`): one immutable snapshot per change, `useSyncExternalStore` hooks with
   selectors. Event topics come from the stream; the layout, sink list and zones, which no event
   carries in full, are read on connect and again when a related event arrives. Meters are
   opt-in: subscribed only while a component uses them.
8. **Mock daemon** (`src/test/mockDaemon.ts`): in-memory `fetch` and `WebSocket` with the token
   rule, topics and a transport, for J3 to J8's component tests too.
9. **Tests first**: client, connection, events and store (connect, event apply, reconnect, auth
   failure, lagged, meters on demand), hooks.
10. **Tauri CSP**: allow the WebSocket to the local daemon.
11. **Docs**: CONTRIBUTING CI table, `crates/gui/README.md`, CHANGELOG, PRD row, report.

## Not in scope

Screens, daemon picker and pairing (J3), stats polling for Health (J8), 1 s polling (A4 is in).
