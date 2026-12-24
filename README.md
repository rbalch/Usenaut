# Usenaut

<img src="docs/assets/usenaut.jpg" alt="Usenaut mascot: an astronaut reaching into a wall of glowing green data panels" align="right" width="240">

**Find the release you would have picked yourself, and see why.**

Ask for a film, an episode or a whole season in plain words. Usenaut searches
[Easynews](https://www.easynews.com/), ranks the results against the taste you keep in TOML
files, shows where every point came from, and downloads what you pick. It runs on your own
machine, for one user, and is written in Rust.

Run `usenaut "dune part two"` to choose a release, or
`usenaut --list "dune part two"` to list the results. `get` is an alias for the bare
request and `search` is an alias for `--list`.

<br clear="right">

## What it does for you

- Ranks every video row by your taste: resolution, source, codec, size, HDR and audio.
- Explains each pick with a score breakdown, and lists what it dropped and why.
- Holds picks to a quality bar (1080p by default) and says whether good 4K turned up.
- Digs when a film is hard to find: other titles, name rescue, LLM phrases, RAR sets.
- Asks before it downloads, then saves at the path Plex expects.
- Keeps a season together from one release, and tells you which episodes diverged.
- Edits your prefs from a sentence ("I've gone off 2160p"), after you approve the diff.
- Falls back to rule-based ranking when your local LLM is down.

## Example

```
 ◢ USENAUT get "dune part two" · step 1 of the ladder
╭ SHORTLIST ────────────────────────────────────────────────────────────────────
│ ■ resolution  ■ source  ■ codec  ■ size/h  ■ audio  ░ penalty
│
│▌1 ★ 51 ░░░░░░░░░░│████████████████████████             ▬▬▬▬▬▬▬▬▬▬▬▬  23.0 GiB
│▌      Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab.mkv
│▌      2160p hevc · web-dl · kebab
│
│ 2   37           │██████████                           ▬▬▬▬▬▬▬▬▬▬▬▬   3.0 GiB
│       Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-ildragonero2.mkv
│       1080p h264 · no source · ildragonero2
│
│ 3   13           │███                                  ▬▬▬▬▬▬▬▬▬▬▬▬   4.2 GiB
 ↑↓ move   enter get it   w why   d dropped   m more   / refine   t steps   q quit
```

This is the shortlist screen of `usenaut "dune part two"`, trimmed to its left half.
The right half explains the highlighted row.

## The screens

On a terminal, `usenaut "<text>"` opens full-screen views. `--plain` keeps the numbered
prompt, and so does piping the output.

- **Shortlist.** The ranked releases as cards, with a bar for each score part. A side panel
  explains the highlighted row, and the dropped releases sit one key away.
- **Dig.** The ladder steps a hard-to-find film took, drawn as a descent.
- **Season.** The plans for a whole season: which release covers how many episodes, and
  what fills the gaps.
- **Dock.** One gauge per file while a download runs, with the rate and the time left.

| Key | Where it works |
|---|---|
| `↑↓` or `j k` | Shortlist: move. Season: choose a plan. |
| `enter` | Shortlist: get the highlighted row. Season: get the highlighted plan. |
| `1-9` | Season: pick that plan. |
| `w` or `x` | Shortlist: why, the score part by part. Season: why. |
| `d` | Shortlist: the dropped releases. |
| `m` | Shortlist: more results. |
| `/` or `r` | Shortlist: refine the search ("no 4k"). |
| `t` | Shortlist: open the dig. Dig: back to the shortlist. |
| `q` | Shortlist, dig and season: quit. |
| `ctrl-c` | Dock: stop, resume later. |

## Install

On NixOS, add the flake input and enable the module:

```nix
{
  inputs.usenaut.url = "github:rbalch/Usenaut";

  outputs = { nixpkgs, usenaut, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      modules = [
        usenaut.nixosModules.default
        { programs.usenaut.enable = true; }
      ];
    };
  };
}
```

Update with `nix flake update usenaut`. There is no binary cache, so the box compiles it.

## Setup

Everything personal lives in `~/.config/usenaut/` (`$XDG_CONFIG_HOME/usenaut/` when set):

- `secrets.toml` holds your Easynews login, plus optional TMDB and NZBGeek keys.
- `config.toml` holds the LLM endpoint, download folders and behaviour.
- `prefs/video.toml` holds your taste in video. `prefs/music.toml` holds music.

```bash
mkdir -p ~/.config/usenaut/prefs
cp docs/examples/prefs/video.toml ~/.config/usenaut/prefs/video.toml
touch ~/.config/usenaut/secrets.toml
chmod 600 ~/.config/usenaut/secrets.toml   # Usenaut refuses to start otherwise
usenaut doctor                             # lists what is missing
```

Write your Easynews username and password into `secrets.toml` yourself, under
`[easynews]`. Every key of every file is in [`docs/reference.md`](docs/reference.md).

## Try it offline

`tryit/` replays recorded Easynews, TMDB and NZBGeek responses and a canned LLM from a local
fixture server. Follow [`tryit/README.md`](tryit/README.md) to run every command with no account.

## Development

Tools come from the tracked `flake.nix`: run `direnv allow` once, or prefix commands with
`nix develop --command`. Run `make check` for lint, Seshat checks and tests.
In each new clone, run `git config --local seshat.base refs/remotes/origin/develop`
once. Use `seshat progress` for a snapshot or `seshat watch` for live updates.
How work gets done here is in [AGENTS.md](AGENTS.md). How Usenaut behaves, for agents, is in
[`docs/reference.md`](docs/reference.md).

## Licence

Apache License 2.0. See [LICENSE](LICENSE).
