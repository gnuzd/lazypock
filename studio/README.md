# lazypock studio

Desktop console for lazypock servers. Tauri 2 + Svelte 5, UI ported from the
Native Shell app in `../studio_nsh`.

## Shape

- `src/` — Svelte UI only. No HTTP and no keys here.
- `src-tauri/` — Rust owns the gRPC channel, device key, session tokens, and the
  project list. The UI calls Tauri commands, not the server.
- `../proto/studio.proto` — the whole public surface. `src-tauri/build.rs` and
  `../crates/grpc/build.rs` generate the client and server from it.

The server serves gRPC on `LAZYPOCK_GRPC_ADDR` (default `0.0.0.0:7700`) and keeps
the old HTTP listener on `LAZYPOCK_LISTEN_ADDR` (default `127.0.0.1:8000`) for
health checks. REST admin routes are gone.

## Run

```sh
# terminal 1: server (needs LAZYPOCK_DATABASE_URL)
cargo run -p lazypock -- serve

# terminal 2: desktop app
cd studio
bun install
bun run tauri dev
```

At the server's first start it prints a setup token. Paste that plus a device
name into the app once; after that the device key signs in on its own.

The app stores `projects.json` and `devices.json` under the Tauri app data
directory (owner-only permissions). Sessions live in memory and refresh shortly
before they expire.

## Notes

- The gRPC listener is plaintext (h2c). Put a TLS terminator in front for remote
  servers; the app uses `https://` and the platform trust roots when the project
  URL says so.
- Renaming a collection and its API rules are supported over gRPC. Field
  add/drop/rename is not exposed yet.
