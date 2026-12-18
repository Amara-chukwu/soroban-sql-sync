/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Base URL of the indexer REST API, e.g. `https://indexer.example.com`. */
  readonly VITE_API_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
