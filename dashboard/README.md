# Dashboard

A web dashboard for the indexer: Vite, React, TypeScript and Tailwind CSS. It
reads the indexer's REST API and shows its health. The events table, auto-refresh
and CI build follow in #73, #74 and #75.

## Requirements

- Node.js 22.12+ or 24 (the versions Vitest supports)
- A running indexer (see the [main README](../README.md)); its REST API listens
  on `API_ADDR`, `127.0.0.1:3000` by default

## Run against a local indexer

```bash
cd dashboard
npm install
npm run dev
```

Open the URL Vite prints (http://localhost:5173 by default).

In development, the app calls `/api/*` on the Vite dev server, which forwards
those requests to the indexer. The browser only talks to the dev server, so the
indexer needs no CORS setup. If your indexer is not on `http://localhost:3000`,
set `INDEXER_URL`:

```bash
INDEXER_URL=http://127.0.0.1:3077 npm run dev
```

## Configuration

Copy `.env.example` to `.env` to keep settings between runs.

| Variable | Used by | Default | Description |
|---|---|---|---|
| `VITE_API_URL` | the app, at build time | `/api` | Base URL of the indexer REST API, e.g. `https://indexer.example.com`. Baked into the bundle by `npm run build`. |
| `INDEXER_URL` | `npm run dev` only | `http://localhost:3000` | Where the dev server proxies `/api` to when `VITE_API_URL` is unset. |

Setting `VITE_API_URL` makes the browser call the indexer directly from another
origin. Add the dashboard's origin to the indexer's `CORS_ALLOWED_ORIGINS`, e.g.
`CORS_ALLOWED_ORIGINS=https://dashboard.example.com`. Without CORS, use the dev
proxy, or serve the built app and the API from the same origin behind a reverse
proxy that maps `/api` to the indexer.

## Build and test

```bash
npm run build      # type-checks, then writes the static site to dist/
npm run preview    # serves dist/ locally
npm test           # Vitest and Testing Library, no indexer needed
npm run typecheck
```

## What it shows

**Indexer health**, from `GET /health`:

- `status`, `database` and `ingestion`, each coloured by value: green for
  healthy values such as `ok` and `connected`, amber for `degraded`,
  red for failures such as `stalled` or `unavailable`. Values it does not know are shown
  as-is in grey.
- `latest_ledger`, the highest ledger stored, or "none yet".
- A loading state while the request runs, and an error state with the API's
  message when it fails or the indexer cannot be reached.
- A Refresh button.

## Layout

```
src/
  api.ts                     REST client; reads VITE_API_URL
  useHealth.ts               loads /health and cancels stale requests
  components/HealthWidget.tsx
  App.tsx, main.tsx
```
