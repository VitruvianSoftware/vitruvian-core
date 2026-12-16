// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// Package relay_status_webhook declares the GitHub webhook that tells the
// relay when a CI run or a release of vitruvian-core finishes, so the relay can
// pass it on to signed-in agents (status pushes; the relay's README, "Status
// pushes: CI runs and releases").
//
// OFF UNTIL SWITCHED ON. Nothing is declared unless the stack config
// relayStatusWebhook is true. Switch it on only after the relay can check the
// signature: the webhook secret is sealed (rotate-relay-github-webhook-secret)
// and the relay's statusHooks are enabled. Once on it must stay on: in Pulumi a
// resource that is not declared is deleted, so a missing secret then fails the
// run instead of deleting the live webhook.
package relay_status_webhook

import (
	"fmt"

	"github.com/VitruvianSoftware/vitruvian-core/infrastructure/pulumi/repo-config/internal/secrets"
	"github.com/pulumi/pulumi-github/sdk/v6/go/github"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi/config"
)

const (
	repoName = "vitruvian-core"
	// The relay's public hook path (relay src/status.rs HOOK_PATH), on the
	// host in gitops/argocd/platform/relay/values.yaml.
	url = "https://relay.vitruviansoftware.dev/hooks/github"
	// The switch, a stack config key (Pulumi.dev.yaml).
	switchCfg = "relayStatusWebhook"
	// Written by `bazel run //tools/gitops:rotate-relay-github-webhook-secret`
	// into both the Actions and Dependabot secret stores. (GitHub forbids
	// secret names starting with GITHUB_.)
	secretEnv = "RELAY_GITHUB_WEBHOOK_SECRET"
	secretCfg = "relayGithubWebhookSecret"
)

// Events are the only two the relay keeps: a finished workflow run and a
// published release. Anything else would only be refused by the relay.
var Events = []string{"workflow_run", "release"}

// Args is the webhook's full desired state, separate from Manage so it can be
// unit-tested without a Pulumi engine.
func Args(secret pulumi.StringInput) *github.RepositoryWebhookArgs {
	events := pulumi.StringArray{}
	for _, e := range Events {
		events = append(events, pulumi.String(e))
	}
	return &github.RepositoryWebhookArgs{
		Repository: pulumi.String(repoName),
		Active:     pulumi.Bool(true),
		Events:     events,
		Configuration: &github.RepositoryWebhookConfigurationArgs{
			Url: pulumi.String(url),
			// The relay refuses anything but a JSON body.
			ContentType: pulumi.String("json"),
			InsecureSsl: pulumi.Bool(false),
			// StringInput does not satisfy StringPtrInput; its Output does.
			Secret: secret.ToStringOutput(),
		},
	}
}

// Manage declares the webhook when the switch is on. With the switch on, the
// secret is REQUIRED: an undeclared resource is deleted, so skipping would
// remove the live webhook, and the relay refuses unsigned deliveries anyway.
func Manage(ctx *pulumi.Context) error {
	cfg := config.New(ctx, "")
	if !cfg.GetBool(switchCfg) {
		return nil
	}
	secret := secrets.EnvOrConfigOptional(cfg, secretEnv, secretCfg)
	if secret == nil {
		return fmt.Errorf("%s is true but %s is not set (nor config %q): refusing "+
			"to run, because not declaring the relay status webhook would DELETE "+
			"the live one. Set it with `bazel run "+
			"//tools/gitops:rotate-relay-github-webhook-secret`",
			switchCfg, secretEnv, secretCfg)
	}
	_, err := github.NewRepositoryWebhook(ctx, "relay-status-webhook", Args(secret))
	return err
}
