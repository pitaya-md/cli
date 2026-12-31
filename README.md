# Pitaya CLI

The `pitaya` command. It talks to the memory of a vault, and it creates, checks, packs, and develops plugins, themes, and templates.

The command is AGPL-3.0-or-later, because it links the engine of the app.

Only `pitaya publish` commits, tags, and pushes, and it asks first. It uses the git and the GitHub CLI that you already have, and never sees your password or token.

## Install

macOS and Linux:

```sh
curl -fsSL https://github.com/pitaya-md/cli/releases/latest/download/install.sh | sh
```

Windows PowerShell:

```powershell
irm https://github.com/pitaya-md/cli/releases/latest/download/install.ps1 | iex
```

The script detects the system, downloads the matching archive from the latest GitHub release, checks `checksums.txt`, and installs `pitaya` into `~/.local/bin`. Set `PITAYA_VERSION=v0.2.0` to pin a release, or `PITAYA_INSTALL_DIR` to choose another folder.

npm, which a cloud agent can already reach:

```sh
npm install -g @pitaya.md/cli
```

## Uninstall

macOS and Linux:

```sh
curl -fsSL https://github.com/pitaya-md/cli/releases/latest/download/uninstall.sh | sh
```

Windows PowerShell:

```powershell
irm https://github.com/pitaya-md/cli/releases/latest/download/uninstall.ps1 | iex
```

The script removes `pitaya` from `~/.local/bin`, or from `PITAYA_INSTALL_DIR` when that folder was used to install. Vaults and CLI config stay where they are.

## Build from source

```sh
cargo build --release
./target/release/pitaya --help
```

The build needs the crates of [pitaya-md/pitaya](https://github.com/pitaya-md/pitaya).

## Memory

```sh
./target/release/pitaya recall "editor GPUI" --agent codex --vault ~/Notes
```

| Command | What it does |
| --- | --- |
| `pitaya recall [query]` | Passages that matter, within a token budget. Without a query, the briefing. |
| `pitaya read <path>` | One section of a note the agent may read. |
| `pitaya remember` | Stores a memory. `--text-file` for several lines. |
| `pitaya revise` / `retire` | Changes or retires a memory. |
| `pitaya suggest` / `suggest-note` | Proposes a change; the note stays until the person accepts. |
| `pitaya mcp` | Answers an agent over standard input, as the app does today. |

Every memory command needs `--agent`. `--run` keeps the writes of one conversation together.

On a machine without the vault, set `PITAYA_AGENT` to the line from Create Access. The command then works on that vault on the sync server, inside the folders that the access reaches. Every access writes memories. One that may edit also changes notes:

| Command | What it does |
| --- | --- |
| `pitaya list [folder]` | The folders and notes of one folder, with the version of each note. |
| `pitaya write <note>` | Creates a note. With `--version`, replaces the text that was read at that version. |
| `pitaya edit <note>` | Changes exact passages (`--old`, `--new`), or adds to the end (`--append`). |
| `pitaya move <note> <new path>` | Moves or renames a note and corrects the links to it. |
| `pitaya delete <note> --version <n>` | Deletes a note. The person can bring it back in Pitaya. |

`pitaya read` shows the version of a note. When someone else changed the note since then, the command keeps both changes, or writes nothing and says so.

The notes are decrypted only on this machine. The command keeps what it downloaded, encrypted with the key of the vault, in the cache folder of the user, and removes it when the access ends.

To undo a change, open the history of the note in Pitaya: each version shows the name of the access that wrote it. Deleted notes come back from Deleted Notes. There is no command that undoes everything an agent did.

Known limit: the line of the access does not say whether the vault is private. A sync server that lies could give the agent another key and read what the agent writes from then on. It could not read the notes that exist. Use a server that you trust.

## Plugin tools

| Command | What it does |
| --- | --- |
| `pitaya create [name]` | Scaffolds a `--plugin`, `--theme`, or `--template`. |
| `pitaya dev` | Builds if needed, copies into a vault, and rebuilds on change. `--once` installs and exits. `--clean` removes only the copy this command installed. |
| `pitaya check` | Runs the Marketplace checks. `--strict` fails on warnings. `--json` prints the report. |
| `pitaya pack` | Writes release assets to `dist/pitaya-build/assets`. |
| `pitaya publish [version]` | Releases the project on GitHub and asks for a place in the Marketplace. |
| `pitaya status` | Shows the version, the downloads, and the blocks in the Marketplace. |
| `pitaya version` | Prints the CLI version. |

`dev` remembers the last vault. You can also pass `--vault` or set `PITAYA_VAULT`.

## Plugins

```sh
pitaya create hello --plugin
cd hello
pitaya dev --vault ~/Notes
pitaya check
pitaya pack
```

The bundle is CommonJS. `@pitaya.md/api`, `@codemirror/state`, and `@codemirror/view` may stay external.

The scaffold brings its own copy of `@pitaya.md/api`, so `create`, `check`, and `pack` work before that package is on npm. The copy in `vendor/pitaya-api` is version 0.1.0 of the package, built from [pitaya-md/pitaya](https://github.com/pitaya-md/pitaya/tree/main/packages/plugin-api).

## Themes

```sh
pitaya create warm-notes --theme
pitaya check
pitaya pack
```

`pack` writes `pitaya.json`, both stylesheets, and any local files the CSS names.

## Templates

```sh
pitaya create daily --template
pitaya check
pitaya pack
pitaya dev --vault ~/Notes --once
```

`pack` writes the share bundle Pitaya reads (`format`, `kind`, `files`). `dev` adds a note template to `<vault>/.pitaya/templates`.

## Publishing

```sh
pitaya publish          # the version in pitaya.json, the first time
pitaya publish minor    # later: patch, minor, major, or a version
```

`publish` needs a public repository on GitHub, all changes committed, and the `release.yml` workflow that `create` wrote. It runs the checks, asks, writes the version, and pushes it with its tag. The workflow makes the release.

The first time, it then opens a request in [pitaya-md/marketplace](https://github.com/pitaya-md/marketplace) with the GitHub CLI, or shows the address of a form that is already filled in. Later versions need no request: the Marketplace finds them within the hour. If the request was refused, fix the project and publish the next version: the same request gets a second look. If something stops halfway, run `pitaya publish` again and it goes on.

`status` and `publish` read `pitaya-md/marketplace`. Set `PITAYA_MARKETPLACE=owner/repo` to use another one.

## Releasing the CLI

1. Set the new version in `npm/package.json` and merge it into `main`.
2. Run the `Release` workflow from `main` with that version. It builds the six programs, creates the tag and the GitHub release, then publishes the npm package as `latest` and `test`. Pushing the tag `v<version>` by hand does the same.

Before it builds anything, the workflow stops when the tag is not the version in `npm/package.json`, or when its commit is not in `main`.

GitHub writes the release notes from the merged pull requests. `.github/release.yml` groups them by the label that each title gets, so a clear title is the changelog entry.

If only the npm step is missing, run the workflow with `npm_only` and the version of the existing tag.

The workflow publishes without a token. The npm package has a trusted publisher for `pitaya-md/cli` and `release.yml`, which must allow `npm publish` and `npm dist-tag`.

## License

AGPL-3.0-or-later. See `LICENSE`.

The name and the logo of Pitaya are not part of the license.
