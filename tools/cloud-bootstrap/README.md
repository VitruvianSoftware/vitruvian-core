# cloud-bootstrap

Turn a Claude Code **cloud** sandbox into a working vitruvian-core dev machine:
the repo's CLI tooling, plus exactly the credentials the session's **profile** is
allowed to hold.

```sh
bazel run //tools/cloud-bootstrap            # install + authenticate (what the hook runs)
bazel run //tools/cloud-bootstrap:whoami     # what does this session actually have?
bazel run //tools/cloud-bootstrap:profiles   # list the declared profiles
```

It normally runs by itself, as the first step of the `SessionStart` hook
(`.claude/session-start.sh`), which runs `tailscale-up.sh` and `kube-setup.sh`
only after it finishes — nobody types anything to bootstrap a session.

`:whoami` is how you check a *cloud* session from the outside: you cannot shell
into one, so ask the agent to run it and report back. If bazel is unavailable for
any reason, the script is directly runnable and takes the same subcommands:

```sh
tools/cloud-bootstrap/cloud-bootstrap.sh whoami
```

### Implementation: a Rust tool and its launcher

The tool is Rust, in `src/cloud_bootstrap/`: standard library only and a single
crate, so one plain `rustc` call builds it. That matters because of where it
runs. The `SessionStart` hook and the cloud environment's *Setup script* run it
before Bazel exists (`bazel` is one of the things it installs), so they run
`cloud-bootstrap.sh`, a launcher that:

1. builds `src/cloud_bootstrap/main.rs` with the image's `rustc` into
   `~/.cache/vitruvian-core/cloud-bootstrap/`, keyed on the rustc version and the
   sources (about a second, once; a later session, or the Setup script's cached
   image, reuses it; a changed source rebuilds and the old build is removed);
2. runs it with the same arguments, so `cloud-bootstrap.sh whoami` and
   `cloud-bootstrap.sh install --force` work as they always did;
3. falls back to `bazel run //tools/cloud-bootstrap:<subcommand>` when there is
   no `rustc` but there is `bazel` (a laptop);
4. keeps the tool's contract when it cannot build at all: `up`, `install` and
   `auth` say why and exit 0, so the session still starts; `whoami` exits 1.

The launcher and the Rust sources are both on the guard-review list: they run at
session start, from the working copy, with the session's credentials, so a
change to either needs James's approval to merge.

## The problem

A cloud session boots a bare Ubuntu box. It has `git`, `go`, `node`, `rustc` and `docker`
— and no `bazel`, no `gh`, no `gcloud`, no `pulumi`, no `direnv`. It also has no
credentials for any of them, and no human at a browser to run `gcloud auth login`
or `pulumi login`. The agent drives these tools, so every credential has to be a
**token a process can present unattended**.

## Two knobs on the cloud environment

> **The service-account key path (`VITRUVIAN_CLOUD_KEY`) cannot be used.** The org
> enforces `iam.disableServiceAccountKeyCreation`
> ([`gcp-org/envs/shared/org_policy.go`](../../infrastructure/pulumi/foundation/gcp-org/envs/shared/org_policy.go)),
> so no such key can be created. The code still honors one if present, but the
> supported path is **keyless, through Pulumi ESC**:
>
> 1. The environment holds `PULUMI_ACCESS_TOKEN`.
> 2. Bootstrap runs `pulumi env open <VITRUVIAN_ESC_ENV> gcp.login.accessToken`
>    (default `ipv1337/vitruvian-core/cloud-session`) for a ~1h GCP access token.
> 3. It checks the token belongs to `sa-pulumi-esc@prj-b-cicd-e096` (override with
>    `VITRUVIAN_ESC_SA`) and refuses any other account.
> 4. It reads the profile's secrets from Secret Manager with that token. The ESC
>    account has `secretAccessor` on exactly the `claude-cloud-*` secrets, declared
>    in the vitruvian-tabs build stack (`apps/suites/vitruvian-tabs/infra/build`).
>
> The token is used only at session start and is not exported. A value already set
> on the environment still wins over Secret Manager.
>
> **If the ESC step fails** (a cold session can run it before the network is ready),
> it is retried 3 times, 5 s apart (`VITRUVIAN_ESC_RETRIES`,
> `VITRUVIAN_ESC_RETRY_DELAY`). A token for the *wrong* account is refused, not
> retried. If it still fails, the banner says why (`identity ✗ … why: …`) and the
> command to re-run: `bash tools/cloud-bootstrap/cloud-bootstrap.sh auth`. When it
> works, the banner shows `identity ✓ … via Pulumi ESC`.

| variable | what it is |
| --- | --- |
| `PULUMI_ACCESS_TOKEN` | **Required.** Lets bootstrap open the ESC environment. It cannot itself live in Secret Manager. |
| `VITRUVIAN_PROFILE` | **Required.** Without it bootstrap does nothing. Selects a row of [`profiles.tsv`](profiles.tsv); use `all`. |
| `VITRUVIAN_ESC_ENV` | optional, defaults to `ipv1337/vitruvian-core/cloud-session`. |

Everything else (`GH_TOKEN`, `TS_AUTHKEY`, `LAB_SA_TOKEN`, `CLAUDE_SSH_KEY`,
`BUILDBUDDY_API_KEY`) comes from Secret Manager, so it can be rotated there
without editing the cloud environment. Seed a value with
`bazel run //tools/gcp-secrets:seed`, or by adding a version to the secret.

### The Setup script field

Put the **install** phase there:

```bash
#!/bin/bash
S=/home/user/vitruvian-core/tools/cloud-bootstrap/cloud-bootstrap.sh
[ -x "$S" ] && exec "$S" install --force
echo "cloud-bootstrap: repo not cloned yet — the SessionStart hook will install instead"
```

The `SessionStart` hook alone is functionally sufficient — it runs `up` (install
*and* auth) at every session start with nobody typing anything. But the Setup
script is the field whose filesystem effects the cloud environment **caches**, so
putting the install there bakes ~250 MB of gcloud + pulumi + tailscale into the
environment image instead of risking a re-download every session. The hook then
re-verifies idempotently, which costs a few `command -v` calls.

Two things that are easy to get wrong:

- **`--force` is required.** Neither `VITRUVIAN_CLOUD_SESSION` nor `CLAUDE_CODE_REMOTE` is set that early, so
  without it the script hits its cloud-session guard and silently no-ops — an
  empty cache with no error to explain why. (For non-Claude cloud sessions, set
  `VITRUVIAN_CLOUD_SESSION=true` on the environment.)
- **It degrades safely.** If the repo is not cloned yet when the Setup script
  runs, it prints one line and exits 0; the hook does the install instead.

Credentials stay in the hook deliberately — you do not want tokens baked into a
cached image.

## The profile is the blast-radius boundary

`profiles.tsv` — not this script, and not the agent — decides which CLIs get
installed and which secrets a session may hold:

| profile | gets | for |
| --- | --- | --- |
| **`all`** | **everything, one service account, one key** | **the default — use this unless you want a narrower session** |
| `core` | bazel, direnv, gh + a GitHub token and a BuildBuddy key | build, test, review, open PRs |
| `infra` | core + gcloud, pulumi + a Pulumi token | Pulumi/GCP infrastructure work |
| `homelab` | core + kubectl, tailscale + the Tailscale auth key and cluster token | tailnet, k3s, node SSH |
| `readonly` | bazel, direnv. **Nothing else.** | untrusted input, third-party code review, a spike |

The narrow rows are **not** the everyday path. They exist for when you
deliberately want a session that *cannot* reach production — reviewing
third-party code, or any session that ingests untrusted input (issue text, PR
comments, a fetched page), where a prompt injection reaching a deploy credential
is the thing you are buying insurance against. `readonly` is the sharpest version
of that: tooling, zero credentials.

### The boundary withholds, not just abstains

A narrow profile does not merely decline to *add* credentials — it **blanks** any
credential the manifest names that no active profile claims. Without that the
boundary was decorative whenever credentials come from the environment rather
than Secret Manager: a `readonly` session still read every token straight out of
the environment while `:whoami` reported *"creds – none"*.

```
$ VITRUVIAN_PROFILE=readonly …
  GH_TOKEN: CLEARED — no active profile declares it
  PULUMI_ACCESS_TOKEN: CLEARED — no active profile declares it
  …
  scrubbed 6 credential(s) this profile is not entitled to
```

**Scope, stated honestly.** This blanks the variables for shells that source
`session.env` — every Bash tool call the agent makes, which is the surface that
matters — but it cannot unset them from the harness's own process environment.
And it only covers credentials **the manifest names**, because guessing at other
variables is scope this tool has no basis for. A narrow profile is a smaller
blast radius, **not a sandbox**.

If you never want that insurance, `all` is a complete and coherent answer and the
rest of this file is optional reading. **Add capability by adding a row, never by
widening one** still holds — it is just that `all` is already the widest row.

## Combining profiles (advanced; usually unnecessary)

`VITRUVIAN_PROFILE=core,homelab` unions their tools and their secrets. **Prefer a
single row that lists what you need** — combining is the escape hatch for holding
two *existing* boundaries at once without defining a third, and it costs three
rules a single row does not.

It does **not** merge privileges into one identity. Each profile keeps its own
service account and reads only its own secrets — every `gcloud secrets versions
access` carries that profile's `--account` and `--project`. That is why combining
is safe, and it is the first thing the test pins. The price:

- **Each profile needs its own key**, in `VITRUVIAN_CLOUD_KEY_<PROFILE>`. The
  shared `VITRUVIAN_CLOUD_KEY` can only satisfy one of them; identity pinning
  refuses the rest rather than authenticating them as the wrong account.
- **The first listed profile with an identity is the primary** — the one that
  becomes ambient for `pulumi`, `gsutil` and a bare `gcloud`
  (`GOOGLE_APPLICATION_CREDENTIALS`, `CLOUDSDK_CORE_PROJECT`). `:whoami` marks it
  `[primary]`.
- **Two profiles mapping the same env var to different secrets is refused.**
  Which credential the session ends up holding must not depend on manifest row
  order. Identical mappings resolve once.

A repeated name is deduped; **one unknown name refuses the whole list**, so there
is no partial bootstrap. None of this applies when you use one row.

## Why one credential and not one per tool

The obvious approach is a token per tool pasted into the environment's variables.
That does not scale and does not rotate — N long-lived secrets, each rotated by
hand, in a box whose own UI warns *"these are visible to anyone using this
environment"*.

So there is exactly one, and its only permission is
`secretmanager.secretAccessor` on that profile's secrets. Everything else is
fetched from Secret Manager at session start — the same mechanism
[`//tools/saas-cli`](../saas-cli) already uses for Neon and Upstash, and
[`//tools/gcp-secrets`](../gcp-secrets) seeds. That buys:

- **one thing to rotate**, per profile, in one place;
- **downstream secrets rotate with no environment edit at all** — change the
  Secret Manager value and the next session picks it up;
- **the credential on the environment is worthless alone.** It cannot deploy,
  read app data, or touch a cluster. It reads a named list of secrets. Full stop.

### Identity pinning

The key's `client_email` **must** equal the `sa_account` its profile declares.
Pasting the `infra` key into an environment labelled `core` is refused, loudly,
and **fails closed** — no secret is read with a key we just declined to trust.
Same reflex as `infrastructure/gcp-identities.tsv`: never trust the ambient
identity, always assert the declared one.

### Placeholders are not credentials

The sandbox pre-sets `GH_TOKEN`, `GITHUB_TOKEN`, `AWS_ACCESS_KEY_ID` and
`CLOUDSDK_AUTH_ACCESS_TOKEN` to short dummy strings. An env var already set on
the environment normally **wins** (that is the no-GCP escape hatch, and how the
existing `TS_AUTHKEY` / `LAB_SA_TOKEN` wiring keeps working) — but a value too
short to be a credential loses to the profile's secret instead. Otherwise the
real token is never fetched and every call 401s against a credential the report
called fine.

`CLOUDSDK_AUTH_ACCESS_TOKEN` gets cleared outright: `//tools/pulumi:pulumi-cmd`
treats a non-empty one as *"ambient credentials present"* and deliberately skips
its `gcp-identities.tsv` pin, so a leftover dummy would send every
`bazel run //…:preview` at GCP with a token that cannot work.

### Why not keyless

CI is keyless — GitHub Actions mints an OIDC token and Workload Identity
Federation exchanges it, so no key exists. A Claude cloud sandbox exposes no OIDC
issuer to federate against, so a key is the floor today. `profiles.tsv` is the
only thing that changes if that stops being true: swap `sa_account` for a WIF
provider and no caller moves.

## Setting up a profile

1. **Create the service account** and grant it `secretmanager.secretAccessor` on
   that profile's secrets — for `all`, that is simply all of them. Declare it in the app's Pulumi stack — the IAM
   half of a secret is code (principles §2.3).
2. **Seed the secret values** (the half that cannot be committed, §2.4):
   ```sh
   bazel run //tools/gcp-secrets:seed -- apps/suites/vitruvian-tabs/infra/build claude-cloud-core-github-token
   ```
3. **Add the row** to `profiles.tsv`.
4. **Set the cloud environment's variables** to `PULUMI_ACCESS_TOKEN` (and
   optionally `VITRUVIAN_PROFILE=<name>`). Do not create a service-account key:
   the org forbids it, and bootstrap authenticates through Pulumi ESC instead
   (see the note under "Two knobs"). If your secrets live in a different
   project than the ESC account can read, grant `sa-pulumi-esc`
   `secretAccessor` on them in the stack that declares them.
5. **Verify** from a session: `bazel run //tools/cloud-bootstrap:whoami`.

## What it installs, and what it deliberately does not

Only what has to exist **before `bazel run` works**: `bazelisk` (as both
`bazelisk` and `bazel`), `direnv`, `gh`, `gcloud`, `pulumi`, `kubectl`, and
`tailscale` + `tailscaled`.

Tailscale is installed here rather than from the cloud environment's *Setup
script* so it is a profile decision like everything else — only `homelab` pays
for it, instead of every environment installing it unconditionally. It comes
from the pinned static tarball rather than `curl https://tailscale.com/install.sh
| sh`, which detects the distro and shells out to apt: same artifact, pinned, and
it does not drag in a repo and keyring the sandbox does not need. Both binaries
install together — `tailscale-up.sh` runs the daemon *and* the client, so a
half-install is worse than none. That hook still starts the daemon each session,
because the environment cache snapshots files, not running processes.

Everything else is already the repo's job and is not duplicated here —
`//tools:bazel_env` exports buildifier, gazelle, aspect, addlicense, format and
the Go/Node/Python/JVM/Ruby toolchains onto `$PATH` via `.envrc`, and bazelisk
takes its version from `.bazelversion`. `direnv` is installed (and hooked into
`~/.bashrc`) precisely so that tree activates.

`gh`, `gcloud` and `pulumi` are pinned in the script and overridable per session
(`GH_VERSION`, `GCLOUD_VERSION`, `PULUMI_VERSION`) — the Squawk/neonctl reasoning:
a surprise major must not land mid-incident. `bazelisk` and `direnv` come from
their version-less `latest` assets on purpose: one is a launcher that honors
`.bazelversion` (the pin that actually determines the build) and the other only
execs `.envrc`, so pinning them would add rot for no reproducibility gain.
`.devcontainer/Dockerfile` takes bazelisk the same way.

## Where things land

Credentials go **outside the workspace** — a stray `git add -A` must not be able
to stage one, and the secret-scan gate would (rightly) fail the push.

```
~/.config/vitruvian-core/cloud/sa-key-<profile>.json   0600   the decoded key, one per profile
~/.config/vitruvian-core/cloud/agent-keys/wren.pem     0600   wren GitHub App key (AGENT_KEY_DIR), when AGENT_WREN_KEY is seeded
~/.config/vitruvian-core/cloud/session.env             0600   the resolved credentials
~/.bashrc                                                     sources the above (marker-delimited)
```

The one exception is `user.bazelrc` (see [Build cache](#build-cache)), which
Bazel will only read from the workspace root. It carries the BuildBuddy API key,
so it is safe for exactly one reason: it is **git-ignored**, and the configurator
re-asserts that on every run rather than assuming a previous run did. That is the
same protection the rule above buys, obtained differently because the file's
location is not ours to choose.

One key file per profile, because several identities can be active at once and
the primary's path is what `GOOGLE_APPLICATION_CREDENTIALS` points at for the
whole session.

`GOOGLE_APPLICATION_CREDENTIALS` points at the key file rather than exporting a
minted access token: a token expires in an hour and a Claude session outlives
that, whereas the key file lets every Google client refresh on its own — and it
is exactly the "ambient credentials present" case `pulumi-cmd` already
documents, so `bazel run //…:preview` works unchanged.

Two carriers take `session.env` to the agent's shell:
- **`$CLAUDE_ENV_FILE`**, when the harness provides one. Claude Code loads it
  into every Bash tool call, and in a new session it is the one that works. The
  bootstrap copies `session.env` into it as its **last** step, after the agent
  keys and anything else that writes `session.env`. Until 2026-12-03 the copy
  ran before `AGENT_KEY_DIR` was exported, so agent shells never got it.
- **`~/.bashrc`**, which sources `session.env` for shells started from the
  profile, such as a resumed session's shell.
The sibling hooks (`tailscale-up.sh`, `kube-setup.sh`) source `session.env`
directly, since hooks are separate processes and would not otherwise see a
`TS_AUTHKEY` or `LAB_SA_TOKEN` fetched from Secret Manager.

## Build cache

The `auth` phase points a plain `bazel` at the shared BuildBuddy cache, for any
profile that both installs `bazel` and declares `BUILDBUDDY_API_KEY`. It
delegates to `//tools/remote:setup` — the same tool a developer runs, which the
launcher builds from `tools/remote/src/main.rs` with plain `rustc` — so the
block written to `user.bazelrc` has one definition and one place that keeps the
file git-ignored.

It belongs here because that config is git-ignored and therefore absent from a
fresh clone: without it a session cold-builds a large polyglot repo on a 4-core
box while holding a working key it never uses. A laptop has someone to run the
setup tool; a cloud session does not.

Four constraints shape it:

- **The key travels in the environment, never as `--key`.** `argv` is
  world-readable through `ps` — the same reason the service-account key travels
  as `--key-file`.
- **`auth`, never `install`.** The block contains the key, and `install` is the
  phase the cloud environment's *Setup script* bakes into a cached image.
- **Cache only, never `--config=remote`.** RBE sets
  `--remote_download_outputs=minimal` and cannot run macOS targets, so as a
  default it would break `bazel run` of local tools and any lane that consumes
  `bazel-bin`.
- **Entitlement is the profile's.** A row that does not name `BUILDBUDDY_API_KEY`
  has already had it scrubbed and must not regain cache *write* access here.

A wrong key degrades **silently**: Bazel treats remote-cache auth errors as
warnings and builds locally, and because the BES upload is async the giveaway
(`UNAUTHENTICATED: Invalid API key`) surfaces on the *next* invocation. Length
cannot catch it — a 20-byte key passes `is_credential` and can still be rejected
— so `whoami` reports the cache as *configured*, not *working*.

Success is **verified, not assumed**: a zero exit is not evidence the block
landed. The configurator touches `user.bazelrc` before writing it, so dying
partway leaves an *empty* file — worse than no file, because `bazel` reads it
happily, the cache stays off for the whole session, and nothing retries now that
a file exists. The block is grepped for afterwards, and a zero-byte leftover is
removed so the next session starts clean. Only ever a zero-byte one: anything
with content is a developer's own config.

## Failure behavior

`up` / `install` / `auth` are **best-effort and always exit 0** — a bootstrap
hiccup must never block the Claude session (same contract as `tailscale-up.sh`
and `kube-setup.sh`) — and say loudly on stderr what went wrong.

`whoami` is the opposite: it exits **non-zero** when the profile is not fully
satisfied, so it works as a gate. It never prints a secret value; a credential is
reported by name and byte length, which is enough to tell a real token from a
truncated paste.

A failed Secret Manager read is retried (the ESC exchange's
`VITRUVIAN_ESC_RETRIES` / `VITRUVIAN_ESC_RETRY_DELAY`, 3 tries 5s apart), because
at session start the first read could fail while every later one worked — and the
scrub then blanked the sandbox's placeholder, so new sessions had no `GH_TOKEN`.
A SessionStart hook's stderr is shown to no one, so each failed read's reason
also goes to `secret-read-errors` in the state dir (0600, this run only; gcloud's
message, never a value). When `whoami` reports a credential `missing`, read that
file first.

An unset or unknown `VITRUVIAN_PROFILE` bootstraps **nothing** and lists the
valid names — as does a list containing one bad name. There is deliberately no
default: a session's capability is a choice, not a fallback.

## Tests

`bazel test //tools/cloud-bootstrap:cloud-bootstrap_test` — hermetic, driving the
real binary's `auth` and `whoami` paths against a fake `gcloud` that records argv. It pins the
properties whose failure would be a privilege escalation or a leak: no implicit
privileged default; a mismatched key refused **and failing closed**; the key
travelling as a `--key-file` path and never as argv bytes (`ps` is world
readable); every secret read account+project pinned; values absent from all
output and landing only in a 0600 file outside the workspace; gcloud's
exit-0-with-`ERROR:` auth failure still fatal; a real ambient value winning and a
placeholder losing; and the ambient-token scrub that keeps the Pulumi wrapper's
identity pin working.

For combined profiles it additionally pins the property that makes combining
safe: each profile's secret is read as **its own** service account, with its own
project, and one profile's SA is never used to read another's secret. Plus
primary selection by list order, conflicting-mapping refusal, dedup, and
all-or-nothing on an unknown name.

For the build cache it pins the two failures that would matter: the API key
reaching `argv` (a leak, since `ps` is world-readable) and the cache being
configured for a profile not entitled to it. Plus the guards that keep it from
producing a config that only *looks* enabled — a placeholder-length key, a
profile with no `bazel`, and a configurator that fails without costing the
session its credentials.

Added with the Rust port: `session.env` is read back by real bash with awkward
values (quotes, `$`, backticks, newlines, a leading `~` or `#`), since every Bash
tool call sources it; a `session.env` written by bash's own `printf %q` (left by
the shell version in a resumed session) is read correctly by `whoami`; an
ambient cache key that no manifest row names is still refused; and the CLI's
subcommand, flag and exit-code contract.

`:cloud-bootstrap_rustc_test` type-checks the crate with the toolchain's own
`rustc` and nothing else, so adding a dependency fails CI instead of breaking
session start on a machine without Bazel. `:cloud-bootstrap_unit_test` covers
the helpers (bash quoting and unquoting, base64, the `client_email` and
tokeninfo extraction). `:cloud-bootstrap_launcher_test` runs `cloud-bootstrap.sh` against a copy of the
tree with a fake `rustc` and `bazel`: one build then reuse, a changed source
rebuilds and prunes, arguments and exit codes pass through, the checkout is the
tool's workspace, a failed build never blocks a session and leaves no
half-written binary, and the `bazel run` fallback.

The installers are not covered — they are network downloads whose only
interesting property is whether `curl` worked.

## Interface
- `[cloud-bootstrap.sh:script entrypoint]`

## Invariants
- None

## Side Effects
- [cloud-bootstrap.sh:152]: `exec "${bin}" "$@"`
- [cloud-bootstrap.sh:166]: `exec bazel run --noshow_progress "//tools/cloud-bootstrap:${target}" -- "$@"`

## Verification
- Run: `bazel test //tools/cloud-bootstrap/...`
