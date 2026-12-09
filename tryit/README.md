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
