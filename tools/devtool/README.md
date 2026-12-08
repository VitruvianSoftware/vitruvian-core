# `//tools/devtool`

Installs, upgrades and checks developer command-line tools on this Mac.

It exists because agent sessions may not run `npm install -g` or `brew install`
(agent-guard refuses them). This target does the same job through the package
manager that already owns each tool, with checks around it. When a tool broke
(the Codex CLI failing with `spawn ... ENOENT`), this is how it gets fixed.

```sh
bazel run //tools/devtool -- list                       # the tools it knows, and how each is installed
bazel run //tools/devtool -- status                     # every tool
bazel run //tools/devtool -- status codex               # one tool
bazel run //tools/devtool -- install codex              # install or repair at the latest version
bazel run //tools/devtool -- install codex --dry-run    # show the commands, change nothing
bazel run //tools/devtool -- upgrade codex              # move to the latest version
bazel run //tools/devtool -- upgrade --all              # every tool that is installed
```

## What `status` tells you

For each tool it lists every copy on `PATH`, in order. The first one (marked
`*`) is the one that runs when you type the command. For each copy it shows:

- `OK`, `OUTDATED` or `BROKEN`, and the version.
- Who installed it: an npm prefix, Homebrew, or a version-manager shim.
- For a broken copy, the first line of the real error.

A copy is `BROKEN` when its version check (`codex --version`) fails, times out
or prints no version number. A broken copy is never reported as "installed".
For a broken npm copy, the version shown is the one in the package's own
`package.json` (`package 0.118.0`), because the program itself cannot say.

The latest version comes from the registry: `npm view <package> version` for npm
tools, `brew info --json=v2` for Homebrew ones, and PyPI JSON
(`https://pypi.org/pypi/<package>/json`) for `uv-tool` Python CLIs. Homebrew's
answer is only as fresh as its last `brew update`; `brew install` and
`brew upgrade` update first.

## Options

| Option | Meaning |
|---|---|
| `--dry-run` | Print the commands that would run, and run none of them. It still reads (versions, the registry), because it has to know what to plan. |
| `--force` | Reinstall even when the tool is current and working. |
| `--version X` | Install exactly `X` (npm and `uv-tool` tools). Homebrew cannot install an arbitrary version. |
| `--all-copies` | Also repair other npm copies of the tool on `PATH` (for example one under a mise node). |
| `--all` | With `upgrade`: every tool on the list that is installed. |

## Which copy gets fixed

For an npm tool, devtool finds the copy that actually runs (the first on `PATH`),
follows it to the npm prefix that owns it (`/opt/homebrew` for
`/opt/homebrew/bin/codex`), and uses **that prefix's own `npm`**, with
`--prefix` set explicitly. So it repairs the install you use, and does not add a
second one. It prints the exact command first:

```text
+ PATH=/opt/homebrew/bin:$PATH /opt/homebrew/bin/npm install -g --prefix /opt/homebrew @openai/codex@0.173.0
```

devtool **never uninstalls first**. It installs over the existing copy, so a
failed install should not leave you without the tool you had. A broken copy (or
`--force`) gets `--force` added, which makes npm fetch the package again even if
it thinks the copy is fine. A copy that works but is old is just upgraded.

If the install fails, devtool exits `2`, shows npm's own output, and says that
nothing was uninstalled. The old copy is as npm left it. In a test against the
real npm, a failed fetch changed nothing. To see what is there now, run
`bazel run //tools/devtool -- status <name>`. For a broken copy that is the same
broken copy you started with, still there to look at.

Other copies on `PATH` are listed, and whether each is broken, but are left
alone unless you pass `--all-copies`. A version-manager shim (mise) is never
touched: it runs whichever copy the manager selects.

If the copy that runs was not installed by npm, devtool says so, uses the first
`npm` on `PATH`, and the check at the end will fail if the new copy is not the
one that runs.

Homebrew tools use `brew install`, `brew upgrade` or `brew reinstall` (with
`--cask` for casks), whichever fits what is there. devtool never runs
`brew uninstall`. `brew reinstall` is Homebrew's own operation; if it fails,
devtool prints Homebrew's output and points you at `status`.

`uv-tool` tools inspect `uv tool list --show-paths` and use `uv tool install`
(with `--upgrade` when updating, `--force` when repairing or reinstalling, and
`<package>==<version>` when pinned). devtool never runs `uv tool uninstall`.

## After every install

devtool re-runs the version check. It must succeed and report the version it
just installed, both for the copy it touched and for `command -v <tool>`. If
not, it exits `2` and prints the exact output of the failing check.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Done: it changed something and it checks out. `status` found nothing wrong. A dry run that would change something. |
| `1` | Nothing to do (already current and working), or `status` found something: the copy that runs is broken or outdated, any other copy is broken, or a tool you named is not installed. |
| `2` | Error: not on the allowlist, bad arguments, a command failed, or the tool still does not run afterwards. |

`status` with no name does not count a tool you simply do not have as a finding.

## Safety

- **Allowlist only.** It refuses any name not in [`tools.json`](tools.json), and
  says how to add one.
- No `sudo`, no `curl | sh`. Only the official registries, through npm and
  Homebrew, with the package name taken from `tools.json` and checked for plain
  characters.
- Every command is printed before it runs.
- Child processes run with your home directory as the working directory, so a
  repo `.npmrc` cannot change where a global install goes.

## The tools

| Name | Installed with | Package |
|---|---|---|
| `codex` | npm global package | `@openai/codex` |
| `opencode` | Homebrew formula | `opencode` |
| `claude` | Homebrew cask | `claude-code@latest` |
| `colab` | uv Python tool | `google-colab-cli` |

The Homebrew names were checked against real Homebrew (`brew info --json=v2
opencode`, `brew info --json=v2 --cask claude-code@latest`). There are two Claude
Code casks: `claude-code` follows the stable channel and trails
(2.1.331 when `claude-code@latest` was 2.1.334), and `claude-code@latest`
follows the latest release. The one installed on this Mac, and the one listed
here, is `claude-code@latest`. Naming the other would install a second copy.

Left off on purpose:

- **`agy`** (Antigravity) is a signed native app that updates itself.
- **`gemini`** here is a wrapper script that runs `npx` against a GitHub URL, so
  there is no installed copy to repair. Add it as `npm` `@google/gemini-cli`
  if you want an installed one.

Skip anything that updates itself or ships inside an app bundle: a second
updater fights the first.

## Adding a tool

Add an entry to [`tools.json`](tools.json) and open a PR:

```json
"name": {
  "method": "npm",              // npm | brew | brew-cask | uv-tool
  "package": "@scope/package",  // registry, Homebrew, or PyPI package name
  "bin": "name",                // command on PATH (defaults to the key)
  "check": ["--version"],       // must print a version number
  "note": "why it is here"
}
```

The unit tests parse the list, so a malformed entry fails `bazel test //tools/devtool/...`.
Add any new package manager method to `src/lib.rs` along with tests that fake
the package manager.

## Tests

`bazel test //tools/devtool/...`. The unit tests cover version comparison and
the decisions. The CLI tests run the real binary against fake `npm`, `brew`,
`uv`, `curl` and tool binaries on a scratch `PATH` and `HOME`, and never touch
the machine they run on. They cover a broken copy being detected, repair using
the owning prefix's npm (with a decoy `npm` first on `PATH`), `uv tool install`
upgrade/force/pinning with `colab version`, refusing a name not on the list,
dry run running nothing, a failed check after install failing cleanly, and a
failed repair or `--force` reinstall leaving the existing copy in place.
