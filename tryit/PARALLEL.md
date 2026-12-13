# Two Try its at once

`tryit/README.md`'s setup is shared: `tryit/config` points every service at port 8765 and
downloads at `/tmp/usenaut-tryit`, and the task files drive the TUI on the tmux socket `tp`.
Two agents running Try its at the same time on that setup talk to each other's fixture server
and see each other's downloads. When an orchestrator brief names a port, a root and a socket
(`PORT`, `ROOT`, `SOCK`), set them up like this instead of the README's setup:

    PORT=8766 SOCK=tp8766                                # the values the brief names
    ROOT=/tmp/usenaut-tryit-$PORT-$(date +%s)            # or the ROOT the brief names; it must not exist yet
    mkdir -p "$ROOT"/{movies,tv,music,data} && cp -r tryit/config "$ROOT/config"
    sed -i "s/8765/$PORT/g; s#/tmp/usenaut-tryit#$ROOT#g" "$ROOT/config/usenaut/config.toml"
    cargo build -q -p usenaut-core --example fixture_server && cargo build -q
    ./target/debug/examples/fixture_server --routes tryit/routes.toml --port "$PORT" &
    export XDG_CONFIG_HOME=$ROOT/config XDG_DATA_HOME=$ROOT/data USENAUT_EASYNEWS_USER=tryit USENAUT_EASYNEWS_PASS=tryit

Then run the task's steps with `--port 8765` read as `--port "$PORT"`, `tmux -L tp` as
`tmux -L "$SOCK"`, and `/tmp/usenaut-tryit` as `$ROOT`. That substitution is not a rewrite
of the step. Compare output after mapping the three back: a saved file's path prints `$ROOT`.
At the end, `kill` the server and `tmux -L "$SOCK" kill-server`. Leave the root in place; never `rm -rf` it (the agents' sandbox refuses it), and start the next run in a new one.
