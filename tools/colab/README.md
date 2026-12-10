# `//tools/colab`

Bazel-wrapped CLI for Google Colab authentication, SSH tunnel key setup, active runtime management, and offline or live verification of Vitruvian Scribe and Vitruvian Speaker Colab GPU workflows.

```sh
bazel run //tools/colab -- status
bazel run //tools/colab -- login [--auth oauth2|adc]
bazel run //tools/colab -- setup-ssh [--force] [--dry-run]
bazel run //tools/colab -- usage [--auth oauth2|adc]
bazel run //tools/colab -- sessions
bazel run //tools/colab -- stop <session-name|--all>
bazel run //tools/colab -- verify [--live] [--gpu T4|L4|A100|H100] [--audio <path>]
```

## Commands

| Command | What it does |
|---|---|
| `status` | Non-interactive check of `colab` CLI (`//tools/devtool -- install colab`), Google OAuth status/balance, ed25519/ECDSA SSH key presence, and installed Scribe/Speaker extensions. Exits 0 when ready, 1 when setup is incomplete. |
| `login` | Runs `colab [--auth oauth2\|adc] usage` interactively so you can complete the browser OAuth flow and print your compute-unit balance. |
| `logout` | Clears the local `colab` OAuth2 token. |
| `usage` | Prints current compute-unit balance and usage rate. |
| `setup-ssh` | Checks `$HOME/.ssh/id_ed25519.pub` and `$HOME/.ssh/id_ecdsa.pub`; if missing (or with `--force`), generates a `0700`/`0600` ed25519 keypair required by `colab ssh --proxy-mode` (which rejects RSA keys). Supports `--dry-run`. |
| `sessions` | Lists active Colab runtimes (`colab sessions`). |
| `stop` | Stops a named Colab session (`-s <name>`) or `--all` active sessions. |
| `verify` | Default offline mode runs Scribe's `--transcribe-colab` dry run and Speaker's `--colab-tts status --json`. With `--live`, runs real end-to-end Colab GPU checks for Scribe transcription, Speaker Voice Lab, and Speaker `--colab-tts start/status/stop` (always tearing down the tunnel/VM in cleanup). |

## Tests

`bazel test //tools/colab/...`. Both the unit tests (`colab_lib_test`) and CLI tests (`colab_cli_test`) run against fake binaries in scratch `HOME`/`PATH` directories and never modify your real `~/.ssh`, Colab session config, or extensions.
