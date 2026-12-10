# tryit/

Offline setup for the Try it steps in `tasks/`: nothing here touches Easynews or the LLM.
`routes.toml` maps search queries to recorded fixtures for the fixture server.
`config/usenaut/config.toml` points the CLI at that server and downloads at `/tmp`.
There is no secrets file: pass `USENAUT_EASYNEWS_USER` and `USENAUT_EASYNEWS_PASS`.
Setup, from the repo root in the devShell:

    cargo build -q -p usenaut-core --example fixture_server && cargo build -q
    ./target/debug/examples/fixture_server --routes tryit/routes.toml --port 8765 &
    export XDG_CONFIG_HOME=$PWD/tryit/config USENAUT_EASYNEWS_USER=tryit USENAUT_EASYNEWS_PASS=tryit
    # ... run the task's steps, then: kill $!

The server also serves downloads: `/dl/...` (Basic auth) redirects to `/farm/...` on the same
server, which serves a fixed byte pattern as long as the row's `rawSize` and answers 401 if a
request carries an `Authorization` header. A real movie is far too big to serve, so add
`--scale N` (for example `--scale 1000`): it divides every `rawSize` by N, in the search
responses and in what is served. Scaled sizes fall outside the size bands, so the ranking under
`--scale` can differ from the unscaled one; use scaled runs to check naming and bytes, not which
row wins. Downloads land under `/tmp/usenaut-tryit/`; `rm -rf` it for a clean start.
