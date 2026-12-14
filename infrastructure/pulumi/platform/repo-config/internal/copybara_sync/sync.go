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

// Package copybara_sync manages the GitHub auth resources that back the
// Copybara bidirectional sync between the vitruvian-core monorepo and each of
// its standalone component repositories.
//
// For every synced component this creates:
//
//  1. A fresh ED25519 SSH key pair (tls.PrivateKey).
//  2. A WRITE deploy key on the STANDALONE repo, so vitruvian-core's export
//     workflow can push the component out to its standalone repo.
//  3. An Actions secret in vitruvian-core holding that key's PRIVATE half
//     (<PROJECT>_SYNC_SSH_KEY), consumed by the export workflow.
//  4. Two Actions secrets in the STANDALONE repo holding GitHub App dispatch
//     credentials (<PROJECT>_DISPATCH_APP_ID / <PROJECT>_DISPATCH_APP_PRIVATE_KEY),
//     consumed by the standalone repo's dispatch workflow to fire a
//     repository_dispatch back into vitruvian-core (the import trigger).
//     TWO-WAY components only — a one-way mirror has no import-back workflow.
//
// For a ONE-WAY mirror (OneWay:true) it additionally creates read-only branch
// protection on the standalone repo's main (require-a-PR, EnforceAdmins=false so
// the export deploy key keeps its admin-context push bypass), codifying the
// read-only-mirror lockdown as code instead of click-ops.
//
// For a mirror that publishes to the Homebrew tap (HomebrewTapKey:true) it
// gives the mirror's own release workflow a key that writes the tap and
// nothing else: a second ED25519 pair, its public half a WRITE deploy key on
// VitruvianSoftware/homebrew-tap, its private half the Actions secret
// HOMEBREW_TAP_DEPLOY_KEY in the standalone repo.
//
// The GitHub App itself is created MANUALLY by the operator; Pulumi only places
// its credentials, which are supplied as Pulumi config secrets (see below).
package copybara_sync

import (
	"fmt"
	"strings"

	"github.com/pulumi/pulumi-github/sdk/v6/go/github"
	"github.com/pulumi/pulumi-tls/sdk/v5/go/tls"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi"
	"github.com/pulumi/pulumi/sdk/v3/go/pulumi/config"

	"github.com/VitruvianSoftware/vitruvian-core/infrastructure/pulumi/repo-config/internal/secrets"
	"github.com/VitruvianSoftware/vitruvian-core/infrastructure/pulumi/repo-config/internal/site_domain"
)

// monorepoRepoName is the GitHub repository name of the monorepo. The export
// workflow lives here and consumes the <PROJECT>_SYNC_SSH_KEY secret.
const monorepoRepoName = "vitruvian-core"

// homebrewTapRepo is the organisation's one Homebrew tap. A mirror with
// HomebrewTapKey writes its formula there.
const homebrewTapRepo = "homebrew-tap"

// vitruvianCodeRepoName is the standalone repository whose release.yml signs
// and notarises macOS bundles inside the vitruvian-code-release environment.
const vitruvianCodeRepoName = "vitruvian-code"

// syncedProject describes one component that is bidirectionally synced between
// the monorepo and a standalone repository.
//
// To onboard another component (devx, homelab, nexus-agent, ...) append an
// entry to syncedProjects below — no other code changes are required.
type syncedProject struct {
	// Name is the component / monorepo subfolder name (e.g. "mcp-slack"). It is
	// uppercase-snaked to form the secret-name prefix (mcp-slack -> MCP_SLACK)
	// and is also used as the config-key prefix for the App credentials.
	Name string

	// StandaloneRepo is the name of the standalone GitHub repository this
	// component is synced with (e.g. "mcp-slack", or the target name
	// "vitruvian-code" when an adopted mirror was renamed in place).
	StandaloneRepo string

	// LegacyRepo is the repository's name BEFORE it was renamed in place, for a
	// CreateRepo mirror that has since been renamed. The Pulumi resource keeps
	// this name, so its URN (github:index/repository:Repository::<LegacyRepo>)
	// does not change: a new resource name would plan to delete the old
	// repository and create an empty one. Only the Name argument moves to
	// StandaloneRepo, which the provider applies as an in-place rename (releases,
	// stars and tags come with it, and GitHub redirects the old URL). A renamed
	// repository is also protected, so if a change ever did plan a replace or a
	// delete, the update would fail instead of removing it.
	LegacyRepo string

	// OneWay marks a component exported monorepo -> standalone only
	// (copy.bara.sky is_one_way): it has no import-back dispatch workflow,
	// so it needs no GitHub App dispatch credentials — only the export SSH
	// key provisioned in steps 1-3 below.
	OneWay bool

	// CreateRepo declares the standalone repository itself as code via github.NewRepository,
	// ensuring zero click-ops or manual repository creation.
	CreateRepo bool

	// Adopt manages an EXISTING standalone repository in Pulumi state via
	// github.NewRepository with pulumi.Import(pulumi.ID(importID)) and
	// pulumi.Protect(true), with arguments matching its live GitHub settings.
	// Once adopted, the Adopt block must remain declared so Pulumi keeps managing
	// the Repository rather than planning to delete it. Mutually exclusive with
	// CreateRepo.
	Adopt *adoptedRepo

	// Description is the repository description used when CreateRepo is true.
	Description string

	// Topics lists the GitHub repository topics to declare when CreateRepo is true.
	Topics []string

	// HomebrewTapKey gives the standalone repo a key that writes the Homebrew
	// tap and nothing else (see the package comment), for a release workflow
	// that writes a formula. A one-way mirror only: its workflows reach it
	// through the monorepo's export, so nothing outside review can use the key.
	HomebrewTapKey bool

	// UnprotectedMirror marks an EXISTING one-way mirror whose main branch had no
	// branch protection when it was onboarded. The read-only protection is then
	// created rather than adopted: pulumi.Import of a protection that does not
	// exist fails the whole update.
	UnprotectedMirror bool

	// PagesDomain publishes a CreateRepo mirror with GitHub Pages at this
	// custom domain. The mirror's own workflow builds and deploys the site
	// (build type "workflow"), the same way site-vitruviansoftware-dev serves
	// vitruviansoftware.dev. The domain's DNS record lives with the website's
	// in internal/site_domain. Declared here, next to the repository, so it is
	// created only once the repository exists.
	PagesDomain string

	// PagesHTTPS makes the Pages site redirect http:// to https://. GitHub
	// refuses it until the domain's certificate exists, so a new PagesDomain
	// mirror starts with it off and turns it on once https://<domain>/ answers.
	PagesHTTPS bool

	// ImportLabel creates the import-to-monorepo label on a CreateRepo mirror
	// that takes contributions (copy.bara.sky is_one_way without export_only).
	// Applying the label is the maintainer's approval to import a mirror pull
	// request, and copybara-import-pr.yaml fails while it is missing.
	ImportLabel bool
}

// adoptedRepo mirrors the live GitHub repository settings for a brownfield
// standalone repository managed in Pulumi state. Passing the live values
// explicitly prevents pulumi-github defaults (such as allowMergeCommit and
// allowRebaseMerge) from causing an import input mismatch.
type adoptedRepo struct {
	// ImportID is the repository ID recorded in Pulumi state at adoption time.
	// When an adopted repository is later renamed in place via RepositoryArgs.Name,
	// terraform-provider-github keeps its original state ID (e.g. "nexus-agent");
	// leaving ImportID on that original value prevents Pulumi from seeing an
	// import-ID mismatch and attempting to re-import the already-managed resource.
	// Defaults to StandaloneRepo when empty.
	ImportID                 string
	Description              string
	Visibility               string
	DeleteBranchOnMerge      bool
	HasIssues                bool
	HasProjects              bool
	HasWiki                  bool
	HasDiscussions           bool
	AllowSquashMerge         bool
	AllowMergeCommit         bool
	AllowRebaseMerge         bool
	AllowAutoMerge           bool
	AllowUpdateBranch        bool
	AllowForking             bool
	IsTemplate               bool
	Archived                 bool
	WebCommitSignoffRequired bool
	SquashMergeCommitTitle   string
	SquashMergeCommitMessage string
	Topics                   []string
}

// syncedProjects is the source of truth for which components have sync auth
// managed by Pulumi. All components reuse a single GitHub App for the import
// dispatch (its id/private-key are supplied per-component as config secrets,
// pointing at the same App), so onboarding a component is just an entry here.
var syncedProjects = []syncedProject{
	{
		// Adopted via pulumi.Import as mcp-slack in PR #4651 and renamed in place
		// to VitruvianSoftware/vitruvian-slack-mcp, preserving releases, stars and
		// tags.
		//
		// Why Name stays "mcp-slack": secretPrefix(Name) drives MCP_SLACK_SYNC_SSH_KEY
		// (read by copybara-export-mcp-slack.yaml), MCP_SLACK_DISPATCH_APP_* (read by
		// the mirror's standalone-only dispatch workflow), the MCP_SLACK_REV_ID commit
		// trailer, and the Pulumi logical name/URN.
		//
		// Why Adopt and ImportID: "mcp-slack" stay: removing Adopt would cause Pulumi
		// to plan deleting the protected Repository resource, and changing ImportID to
		// "vitruvian-slack-mcp" would make Pulumi re-import because
		// terraform-provider-github retains state ID "mcp-slack" across an in-place
		// repository rename.
		Name:           "mcp-slack",
		StandaloneRepo: "vitruvian-slack-mcp",
		Adopt: &adoptedRepo{
			ImportID:                 "mcp-slack",
			Description:              "Production-ready Slack MCP Server with dual-token capabilities for deep workspace orchestration and user context preservation.",
			Visibility:               "public",
			DeleteBranchOnMerge:      false,
			HasIssues:                true,
			HasProjects:              true,
			HasWiki:                  true,
			HasDiscussions:           false,
			AllowSquashMerge:         true,
			AllowMergeCommit:         true,
			AllowRebaseMerge:         true,
			AllowAutoMerge:           false,
			AllowUpdateBranch:        false,
			AllowForking:             true,
			IsTemplate:               false,
			Archived:                 false,
			WebCommitSignoffRequired: false,
			SquashMergeCommitTitle:   "COMMIT_OR_PR_TITLE",
			SquashMergeCommitMessage: "COMMIT_MESSAGES",
			Topics:                   []string{"ai-agent", "claude-code", "docker", "mcp", "model-context-protocol", "rust", "slack"},
		},
	},
	{
		// Adopted via pulumi.Import as devx in PR #4651 and renamed in place to
		// VitruvianSoftware/vitruvian-devx, preserving releases, stars and tags.
		// Name stays "devx" so DEVX_SYNC_SSH_KEY, DEVX_DISPATCH_APP_*, DEVX_REV_ID
		// and the Repository URN are unchanged; Adopt and ImportID: "devx" stay
		// because terraform-provider-github keeps state ID "devx" across the rename
		// and removing Adopt would plan deleting the protected repository (see
		// mcp-slack and nexus-agent).
		Name:           "devx",
		StandaloneRepo: "vitruvian-devx",
		Adopt: &adoptedRepo{
			ImportID:                 "devx",
			Description:              "Supercharged local dev environment",
			Visibility:               "public",
			DeleteBranchOnMerge:      true,
			HasIssues:                true,
			HasProjects:              false,
			HasWiki:                  false,
			HasDiscussions:           true,
			AllowSquashMerge:         true,
			AllowMergeCommit:         true,
			AllowRebaseMerge:         true,
			AllowAutoMerge:           false,
			AllowUpdateBranch:        false,
			AllowForking:             true,
			IsTemplate:               false,
			Archived:                 false,
			WebCommitSignoffRequired: false,
			SquashMergeCommitTitle:   "COMMIT_OR_PR_TITLE",
			SquashMergeCommitMessage: "COMMIT_MESSAGES",
			Topics:                   []string{"cli", "cloudflare", "developer-experience", "developer-tools", "devops", "golang", "local-development", "ngrok-alternative", "platform", "platform-engineering", "podman", "tailscale"},
		},
	},
	{
		// Adopted via pulumi.Import as homelab in PR #4651 and renamed in place to
		// VitruvianSoftware/vitruvian-homelab, preserving releases, stars and tags.
		// Name stays "homelab" so HOMELAB_SYNC_SSH_KEY, HOMELAB_DISPATCH_APP_*,
		// HOMELAB_REV_ID and the Repository URN are unchanged; Adopt and ImportID:
		// "homelab" stay because terraform-provider-github keeps state ID "homelab"
		// across the rename and removing Adopt would plan deleting the protected
		// repository (see mcp-slack and nexus-agent).
		Name:           "homelab",
		StandaloneRepo: "vitruvian-homelab",
		Adopt: &adoptedRepo{
			ImportID:                 "homelab",
			Description:              "A CLI tool for declaratively provisioning and managing multi-node Kubernetes homelab clusters on macOS using Lima VZ and K3s",
			Visibility:               "public",
			DeleteBranchOnMerge:      true,
			HasIssues:                true,
			HasProjects:              true,
			HasWiki:                  true,
			HasDiscussions:           false,
			AllowSquashMerge:         true,
			AllowMergeCommit:         false,
			AllowRebaseMerge:         false,
			AllowAutoMerge:           true,
			AllowUpdateBranch:        false,
			AllowForking:             true,
			IsTemplate:               false,
			Archived:                 false,
			WebCommitSignoffRequired: false,
			SquashMergeCommitTitle:   "PR_TITLE",
			SquashMergeCommitMessage: "BLANK",
			Topics:                   []string{"argocd", "cli", "homelab", "k3s", "kubernetes", "lima"},
		},
	},
	{
		// Adopted via pulumi.Import as nexus-agent in PR #4581 and renamed in place
		// to VitruvianSoftware/vitruvian-code in PR #4582, preserving releases, stars
		// and tags.
		//
		// Why Name stays "nexus-agent": secretPrefix(Name) drives NEXUS_AGENT_SYNC_SSH_KEY
		// (read by copybara-export-nexus-agent.yaml), NEXUS_AGENT_DISPATCH_APP_* (read by
		// the mirror's standalone-only dispatch workflow), and the NEXUS_AGENT_REV_ID
		// commit trailer; secretName on github.ActionsSecret is ForceNew, so Pulumi
		// aliases cannot make renaming Name a no-op in state.
		//
		// Why Adopt and ImportID: "nexus-agent" stay: removing Adopt would cause Pulumi
		// to plan deleting the protected Repository resource, and changing ImportID to
		// "vitruvian-code" would make Pulumi re-import because terraform-provider-github
		// retains state ID "nexus-agent" across an in-place repository rename.
		Name:           "nexus-agent",
		StandaloneRepo: "vitruvian-code",
		Adopt: &adoptedRepo{
			ImportID:                 "nexus-agent",
			Description:              "Vitruvian Code: a macOS menu bar app and Telegram bot that connects your messages to local AI coding tools.",
			Visibility:               "public",
			DeleteBranchOnMerge:      true,
			HasIssues:                true,
			HasProjects:              true,
			HasWiki:                  false,
			HasDiscussions:           false,
			AllowSquashMerge:         true,
			AllowMergeCommit:         false,
			AllowRebaseMerge:         false,
			AllowAutoMerge:           false,
			AllowUpdateBranch:        false,
			AllowForking:             true,
			IsTemplate:               false,
			Archived:                 false,
			WebCommitSignoffRequired: false,
			SquashMergeCommitTitle:   "COMMIT_OR_PR_TITLE",
			SquashMergeCommitMessage: "COMMIT_MESSAGES",
			Topics: []string{
				"ai-agent",
				"cli",
				"gemini",
				"llm",
				"macos",
				"menubar-app",
				"ollama",
				"telegram-bot",
			},
		},
	},
	{
		Name:           "oauth-user-inspector",
		StandaloneRepo: "oauth-user-inspector",
	},
	{
		// pulumi-library is EXPORT-ONLY (copy.bara.sky export_only): developed and
		// published from the monorepo, its public repo a read-only mirror. OneWay
		// skips the import-back dispatch credentials — it needs only the export
		// SSH deploy key (PULUMI_LIBRARY_SYNC_SSH_KEY), consumed by
		// copybara-export-pulumi-library.yaml.
		Name:           "pulumi-library",
		StandaloneRepo: "pulumi-library",
		OneWay:         true,
	},
	{
		// Export-only reference mirror. Name uppercase-snakes to
		// PULUMI_GO_EXAMPLE_FOUNDATION -> PULUMI_GO_EXAMPLE_FOUNDATION_SYNC_SSH_KEY,
		// consumed by copybara-export-pulumi-go-example-foundation.yaml.
		Name:           "pulumi_go-example-foundation",
		StandaloneRepo: "pulumi_go-example-foundation",
		OneWay:         true,
	},
	{
		Name:           "pulumi_ts-example-foundation",
		StandaloneRepo: "pulumi_ts-example-foundation",
		OneWay:         true,
	},
	{
		// Export-only standalone mirror for the Roborock vacuum integration,
		// CLI, FastMCP server, and plugins (apps/mcp/vitruvian-roborock-mcp).
		// Renamed in place from VitruvianSoftware/mcp-roborock to VitruvianSoftware/vitruvian-roborock-mcp.
		// The Pulumi resource keeps the name "mcp-roborock" (LegacyRepo), and so do the
		// secret names and the export workflow file, so nothing is deleted.
		Name:           "mcp-roborock",
		StandaloneRepo: "vitruvian-roborock-mcp",
		LegacyRepo:     "mcp-roborock",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Roborock vacuum integration, local daemon, FastMCP server, and plugins for Claude Code and Antigravity",
		Topics:         []string{"antigravity-plugin", "claude-code-plugin", "gemini-cli-extension", "mcp", "model-context-protocol", "roborock", "rust"},
	},
	{
		// Standalone mirror for the gh-watch Antigravity plugin
		// (apps/antigravity/plugins/gh-watch). Public, so anyone can
		// install it with `agy plugin install https://github.com/VitruvianSoftware/gh-watch`.
		// Name uppercase-snakes to GH_WATCH -> GH_WATCH_SYNC_SSH_KEY, consumed by
		// copybara-export-gh-watch.yaml.
		Name:           "gh-watch",
		StandaloneRepo: "gh-watch",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Antigravity plugin that watches your GitHub pull requests and wakes the agent when CI fails, conflicts appear or the change lands",
		Topics:         []string{"antigravity-plugin", "claude-code-plugin", "developer-tools", "github-actions", "pull-requests"},
	},
	{
		// Export-only mirror of the vitruvian-orchestrator Antigravity plugin
		// (apps/antigravity/plugins/vitruvian-orchestrator becomes its root, the
		// shape `agy plugin install <repo url>` wants). Name uppercase-snakes to
		// VITRUVIAN_ORCHESTRATOR_ANTIGRAVITY_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-orchestrator-antigravity.yaml.
		Name:           "vitruvian-orchestrator-antigravity",
		StandaloneRepo: "vitruvian-orchestrator-antigravity",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Antigravity plugin: a lead agent plans the work, specialist agents do it, and a live panel shows the plan, the board and the spend",
		Topics:         []string{"ai-agents", "antigravity-plugin", "multi-agent", "orchestration"},
	},
	{
		// Export-only mirror of the vitruvian-orchestrator OpenCode plugin
		// (apps/opencode/plugins/vitruvian-orchestrator becomes its root). Its
		// release.yml publishes @vitruviansoftware/opencode-vitruvian-orchestrator
		// to npm with trusted publishing. Name uppercase-snakes to
		// VITRUVIAN_ORCHESTRATOR_OPENCODE_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-orchestrator-opencode.yaml.
		Name:           "vitruvian-orchestrator-opencode",
		StandaloneRepo: "vitruvian-orchestrator-opencode",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "OpenCode plugin: a lead agent plans the work, specialist agents do it, and a live sidebar shows the plan, the board and the spend",
		Topics:         []string{"ai-agents", "multi-agent", "opencode-plugin", "orchestration", "typescript"},
	},
	{
		// Export-only mirror of the vitruvian-orchestrator Claude Code plugin
		// (apps/claude-code/plugins/vitruvian-orchestrator becomes its root)
		// so Anthropic's Official Plugin Directory can download it within its
		// 50 MiB repository cap. Name uppercase-snakes to
		// VITRUVIAN_ORCHESTRATOR_CLAUDE_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-orchestrator-claude.yaml.
		Name:           "vitruvian-orchestrator-claude",
		StandaloneRepo: "vitruvian-orchestrator-claude",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Claude Code plugin: a lead agent plans the work, specialist agents do it, and a live panel shows the plan, the board and the spend",
		Topics:         []string{"ai-agents", "claude-code-plugin", "multi-agent", "orchestration"},
	},
	{
		// Export-only mirror of the vitruvian-tesla-mcp Go CLI, MCP server,
		// and agent plugins (apps/mcp/vitruvian-tesla-mcp becomes its root).
		// Name uppercase-snakes to VITRUVIAN_TESLA_MCP_SYNC_SSH_KEY, consumed
		// by copybara-export-vitruvian-tesla-mcp.yaml.
		Name:           "vitruvian-tesla-mcp",
		StandaloneRepo: "vitruvian-tesla-mcp",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Check on and control a Tesla through Tesla's signed Fleet API from one Go binary (teslactl) and MCP server",
		Topics:         []string{"antigravity-plugin", "claude-code-plugin", "gemini-cli-extension", "go", "mcp", "model-context-protocol", "tesla"},
	},
	{
		// Export-only mirror of the vitruvian-pagerduty-mcp Rust CLI (pdctl),
		// MCP server, dashboard and agent plugins
		// (apps/mcp/vitruvian-pagerduty-mcp becomes its root). Name
		// uppercase-snakes to VITRUVIAN_PAGERDUTY_MCP_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-pagerduty-mcp.yaml.
		Name:           "vitruvian-pagerduty-mcp",
		StandaloneRepo: "vitruvian-pagerduty-mcp",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Triage and resolve PagerDuty incidents with an AI agent: runbooks, a CLI (pdctl), an MCP server and a dashboard over PagerDuty's official MCP server",
		Topics:         []string{"antigravity-plugin", "claude-code-plugin", "gemini-cli-extension", "incident-response", "mcp", "model-context-protocol", "pagerduty", "rust", "sre"},
	},
	{
		// Export-only mirror for the vitruviansoftware.dev website
		// (apps/web/vitruviansoftware-dev). The repo already exists and stays the
		// GitHub Pages publisher for the custom domain: the monorepo exports the
		// subtree and the mirror's own jekyll.yml builds and deploys it. Name
		// uppercase-snakes to SITE_VITRUVIANSOFTWARE_DEV_SYNC_SSH_KEY, consumed by
		// copybara-export-site-vitruviansoftware-dev.yaml.
		Name:              "site-vitruviansoftware-dev",
		StandaloneRepo:    "site-vitruviansoftware-dev",
		OneWay:            true,
		UnprotectedMirror: true,
	},
	{
		// The public home of the Vitruvian tool SDK (packages/vitruvian-sdk).
		// Export-only: developed here, released from the mirror, whose own
		// release.yml tags vX.Y.Z and go/vX.Y.Z, attaches the vitruvian-tool
		// binary and writes its formula to the tap with HOMEBREW_TAP_DEPLOY_KEY.
		// Name uppercase-snakes to VITRUVIAN_SDK_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-sdk.yaml.
		Name:           "vitruvian-sdk",
		StandaloneRepo: "vitruvian-sdk",
		OneWay:         true,
		CreateRepo:     true,
		HomebrewTapKey: true,
		Description:    "Vitruvian Tool SDK: build extensions for Vitruvian Atrium with the protocol, the Swift kit and the vitruvian-tool command",
	},
	{
		// Vitruvian Userkit (apps/extensions/chrome/vitruvian-userkit): Stylus and
		// Violentmonkey as tenants of one Chrome extension, GPL-3.0. Export-only:
		// developed here; the mirror is the public source the GPL owes and releases
		// itself (its own release.yml tags vX.Y.Z and attaches the extension zip).
		// Name uppercase-snakes to VITRUVIAN_USERKIT_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-userkit.yaml.
		Name:           "vitruvian-userkit",
		StandaloneRepo: "vitruvian-userkit",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian Userkit: your own styles and scripts for any website. Stylus and Violentmonkey in one Chrome extension (GPL-3.0)",
	},
	{
		// Vitruvian GitHub for Vitruvian Atrium (apps/extensions/atrium/vitruvian-github).
		// Export-only: developed here, released from the mirror, whose own
		// release.yml tags vX.Y.Z and attaches the tool's zip, which
		// catalog/tools.json pins by checksum. No tap key: nothing of it goes
		// to Homebrew. Name uppercase-snakes to
		// VITRUVIAN_TOOL_GITHUB_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-tool-github.yaml.
		// Renamed in place from VitruvianSoftware/vitruvian-tool-github to VitruvianSoftware/vitruvian-github.
		// The Pulumi resource keeps the name "vitruvian-tool-github" (LegacyRepo), and so do the
		// secret names and the export workflow file, so nothing is deleted.
		Name:           "vitruvian-tool-github",
		StandaloneRepo: "vitruvian-github",
		LegacyRepo:     "vitruvian-tool-github",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian GitHub: pull requests and checks in the Vitruvian Atrium Dynamic Island, and a GravaStar mouse as a status light",
	},
	{
		// Vitruvian Atrium (apps/desktop/vitruvian-atrium), a GPL-3.0-or-later fork
		// of vorssaint-utils. Export-only: the mirror is the public source the
		// GPL owes with every DMG; releases still ship from the monorepo. Name
		// uppercase-snakes to VITRUVIAN_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian.yaml.
		// Renamed in place from VitruvianSoftware/vitruvian to VitruvianSoftware/vitruvian-atrium.
		// The Pulumi resource keeps the name "vitruvian" (LegacyRepo), and so do the
		// secret names and the export workflow file, so nothing is deleted.
		Name:           "vitruvian",
		StandaloneRepo: "vitruvian-atrium",
		LegacyRepo:     "vitruvian",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian Atrium: a macOS menu bar utility hub. GPL-3.0 fork of vorssaint-utils, not an official Vorssaint build",
	},
	{
		// Courier (apps/desktop/courier), AGPL-3.0-or-later. Export-only: the
		// mirror is the public source the AGPL owes; releases ship from the
		// monorepo. COURIER_SYNC_SSH_KEY, consumed by copybara-export-courier.yaml.
		// Renamed in place from VitruvianSoftware/courier to VitruvianSoftware/vitruvian-courier.
		// The Pulumi resource keeps the name "courier" (LegacyRepo), and so do the
		// secret names and the export workflow file, so nothing is deleted.
		Name:           "courier",
		StandaloneRepo: "vitruvian-courier",
		LegacyRepo:     "courier",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian Courier: every chat app in one inbox, as a native macOS app",
		Topics:         []string{"beeper", "go", "macos", "matrix", "messaging", "swift"},
	},
	{
		// Vitruvian Speaker (apps/desktop/vitruvian-speaker), formerly HomeSpeaker, MIT. Export-only.
		// HOME_SPEAKER_SYNC_SSH_KEY, consumed by copybara-export-home-speaker.yaml.
		// Renamed in place from VitruvianSoftware/home-speaker to VitruvianSoftware/vitruvian-speaker.
		// The Pulumi resource keeps the name "home-speaker" (LegacyRepo), and so do the
		// secret names and the export workflow file, so nothing is deleted.
		Name:           "home-speaker",
		StandaloneRepo: "vitruvian-speaker",
		LegacyRepo:     "home-speaker",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian Speaker: a macOS menu bar app that reads agent replies and messages aloud on Google Home speakers, this Mac or your phone",
		Topics:         []string{"apple-silicon", "local-ai", "macos", "mlx", "qwen3-tts", "swift"},
	},
	{
		// Vitruvian Remote (apps/mobile/vitruvian-remote), MIT: the Android app
		// plus its Mac agent and menu. Export-only. VITRUVIAN_REMOTE_SYNC_SSH_KEY,
		// consumed by copybara-export-vitruvian-remote.yaml.
		Name:           "vitruvian-remote",
		StandaloneRepo: "vitruvian-remote",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian Remote: an Android remote control and observability console for a Mac",
	},
	{
		// The ESP32-S3 Desk Companion firmware (apps/embedded/esp32-s3), MIT.
		// Export-only. ESP32_DESK_COMPANION_SYNC_SSH_KEY, consumed by
		// copybara-export-esp32-desk-companion.yaml.
		// Renamed in place from VitruvianSoftware/esp32-desk-companion to VitruvianSoftware/vitruvian-deck.
		// The Pulumi resource keeps the name "esp32-desk-companion" (LegacyRepo), and so do the
		// secret names and the export workflow file, so nothing is deleted.
		Name:           "esp32-desk-companion",
		StandaloneRepo: "vitruvian-deck",
		LegacyRepo:     "esp32-desk-companion",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Firmware that turns a Waveshare ESP32-S3 touch display into a Mac desk companion: live metrics and shortcut buttons",
	},
	{
		// Vitruvian Wand (apps/suites/vitruvian-wand), MIT: the Daydream
		// controller air mouse for macOS, Linux, Android and Android TV.
		// Export-only: developed and released from the monorepo, the mirror is
		// its public source. VITRUVIAN_WAND_SYNC_SSH_KEY, consumed by
		// copybara-export-vitruvian-wand.yaml.
		Name:           "vitruvian-wand",
		StandaloneRepo: "vitruvian-wand",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian Wand: a Google Daydream controller as an air mouse for macOS, Linux, Android and Android TV",
	},
	{
		// Mini Party (apps/web/mini-party), MIT: party mini-games for up to 4
		// players. Export-only, and the GitHub Pages publisher for
		// mini-games.vitruviansoftware.dev: the mirror's pages.yml builds the
		// static site on every export. MINI_PARTY_SYNC_SSH_KEY, consumed by
		// copybara-export-mini-party.yaml.
		// Renamed in place from VitruvianSoftware/mini-party to
		// VitruvianSoftware/vitruvian-party. The Pulumi resource, secret names
		// and the export workflow keep "mini-party" (LegacyRepo), so nothing
		// is deleted; the Pages site is replaced (see NewRepositoryPages).
		Name:           "mini-party",
		StandaloneRepo: "vitruvian-party",
		LegacyRepo:     "mini-party",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Mini Party: rapid-fire party mini-games for up to 4 players",
		// Capitalised on purpose: see the warning above NewRepositoryPages.
		// On 2026-11-19 an update that changed only https_enforced removed
		// the domain; this spelling differs from what state holds, so the
		// provider sends it and GitHub restores the domain (DNS names
		// ignore case). Flip the case again whenever a Pages change must
		// keep the domain.
		PagesDomain: "Mini-games." + site_domain.Apex,
		// Left false although GitHub enforces HTTPS: it turned enforcement
		// on by itself when the domain was reattached (2026-11-19; http://
		// answers 301 to https://). State also holds false, so no update is
		// planned, which is what keeps the domain safe (see above). Do not
		// "fix" this to true on its own.
		PagesHTTPS: false,
	},
	{
		// Tinkerglass (apps/embedded/tinkerglass), AGPL-3.0-or-later: open-source
		// mod platform for DJI Goggles 3. Export-only: the mirror is the public
		// source the AGPL owes; releases ship from the monorepo.
		// TINKERGLASS_SYNC_SSH_KEY, consumed by copybara-export-tinkerglass.yaml.
		Name:           "tinkerglass",
		StandaloneRepo: "tinkerglass",
		OneWay:         true,
		CreateRepo:     true,
		Description:    "Vitruvian mirror of tinkerglass: open-source mod platform for DJI Goggles 3 (AGPL-3.0)",
	},
	{
		// The Vitruvian Userkit catalog (catalog/userkit): styles and scripts
		// people install from Userkit's Catalog tab. App catalogs are named
		// catalog-<app>. It takes contributions: a pull request on the mirror
		// that a maintainer labels import-to-monorepo comes back as a monorepo
		// pull request (copybara-import-pr.yaml). OneWay: imports are polled
		// with the shared App's token, so the mirror holds no App credentials;
		// it needs only the export key (CATALOG_USERKIT_SYNC_SSH_KEY, consumed
		// by copybara-export-catalog-userkit.yaml).
		Name:           "catalog-userkit",
		StandaloneRepo: "catalog-userkit",
		OneWay:         true,
		CreateRepo:     true,
		ImportLabel:    true,
		Description:    "Styles and scripts for Vitruvian Userkit, installable from its Catalog tab. Contributions welcome",
		Topics:         []string{"userscripts", "userstyles", "userkit", "violentmonkey", "stylus", "chrome-extension"},
	},
}

// secretPrefix converts a project name into the UPPER_SNAKE prefix used for its
// Actions secret names, mirroring starter_repos.go (ReplaceAll "-" -> "_",
// then ToUpper). e.g. "mcp-slack" -> "MCP_SLACK".
func secretPrefix(projectName string) string {
	return strings.ToUpper(strings.ReplaceAll(projectName, "-", "_"))
}

// repoResourceName is the Pulumi resource name of a CreateRepo mirror's
// Repository: the name it was first declared under (LegacyRepo once renamed),
// never the live GitHub name. Keeping it fixed is what makes a rename an
// in-place update rather than a delete and create.
func repoResourceName(p syncedProject) string {
	if p.LegacyRepo != "" {
		return p.LegacyRepo
	}
	return p.StandaloneRepo
}

// syncAppCreds returns the shared GitHub App id + private key. A single App backs
// the import-back dispatch for every component plus the monorepo-side automation.
// In CI the values are injected from the SYNC_APP_ID / SYNC_APP_PRIVATE_KEY
// pipeline secrets (env); locally they fall back to the gitignored Pulumi stack
// config (syncAppId / syncAppPrivateKey). The secret never lives in git.
func syncAppCreds(cfg *config.Config) (pulumi.StringInput, pulumi.StringInput) {
	return secrets.EnvOrConfig(cfg, "SYNC_APP_ID", "syncAppId"),
		secrets.EnvOrConfig(cfg, "SYNC_APP_PRIVATE_KEY", "syncAppPrivateKey")
}

// ManageSyncAuth provisions the sync-auth resources for every synced project.
func ManageSyncAuth(ctx *pulumi.Context) error {
	cfg := config.New(ctx, "")
	// Shared GitHub App backing every component's import dispatch and the
	// monorepo-side automation (one App; see syncAppCreds).
	appID, appKey := syncAppCreds(cfg)

	for _, project := range syncedProjects {
		if project.CreateRepo && project.Adopt != nil {
			return fmt.Errorf("copybara_sync: project %q sets both CreateRepo and Adopt", project.Name)
		}
		if project.PagesDomain != "" && !project.CreateRepo {
			return fmt.Errorf("copybara_sync: project %q sets PagesDomain without CreateRepo", project.Name)
		}
		prefix := secretPrefix(project.Name)

		var repo *github.Repository
		var adoptedRepoRes *github.Repository
		if project.CreateRepo {
			var repoErr error
			var repoOpts []pulumi.ResourceOption
			if project.LegacyRepo != "" {
				repoOpts = append(repoOpts, pulumi.Protect(true))
			}
			repoArgs := &github.RepositoryArgs{
				Name:                pulumi.String(project.StandaloneRepo),
				Description:         pulumi.String(project.Description),
				Visibility:          pulumi.String("public"),
				DeleteBranchOnMerge: pulumi.Bool(true),
				AllowAutoMerge:      pulumi.Bool(true),
				HasIssues:           pulumi.Bool(true),
				AutoInit:            pulumi.Bool(true),
				SecurityAndAnalysis: &github.RepositorySecurityAndAnalysisArgs{
					SecretScanning: &github.RepositorySecurityAndAnalysisSecretScanningArgs{
						Status: pulumi.String("enabled"),
					},
					SecretScanningPushProtection: &github.RepositorySecurityAndAnalysisSecretScanningPushProtectionArgs{
						Status: pulumi.String("enabled"),
					},
				},
			}
			if len(project.Topics) > 0 {
				repoArgs.Topics = pulumi.ToStringArray(project.Topics)
			}
			repo, repoErr = github.NewRepository(ctx, repoResourceName(project), repoArgs, repoOpts...)
			if repoErr != nil {
				return repoErr
			}
			if project.ImportLabel {
				if _, err := github.NewIssueLabel(ctx, project.Name+"-import-label", &github.IssueLabelArgs{
					Repository:  repo.Name,
					Name:        pulumi.String("import-to-monorepo"),
					Color:       pulumi.String("0e8a16"),
					Description: pulumi.String("Maintainer-approved: import this pull request into vitruvian-core for review and merge"),
				}, pulumi.DependsOn([]pulumi.Resource{repo})); err != nil {
					return err
				}
			}
			if project.PagesDomain != "" {
				// WARNING: an update that does not change the cname REMOVES the
				// custom domain. The provider's update
				// (terraform-provider-github resource_github_repository_pages.go)
				// sends cname only when it changed, and otherwise sends
				// cname: null, which GitHub reads as "remove the domain". It
				// also never re-reads GitHub after an update. That took
				// mini-games.vitruviansoftware.dev offline on 2026-11-19 when
				// only https_enforced changed. So never change PagesHTTPS or
				// any other Pages argument on its own: change the
				// PagesDomain's letter case in the same commit, so the update
				// carries the domain.
				//
				// The custom domain also takes TWO applies when the site is
				// first created: the provider's create stores GitHub's empty
				// cname before it reads the requested one, so it never sends
				// it. The next apply sees the difference and sets it.
				// Named by component, so a repository rename keeps the same
				// resource. `repository` forces a replace in the provider, and
				// GitHub allows one Pages site per repository, so the old site
				// must go before the new one is created (DeleteBeforeReplace):
				// a rename takes the site down until the follow-up apply that
				// sets the domain the create drops.
				pagesArgs := &github.RepositoryPagesArgs{
					Repository: repo.Name,
					BuildType:  pulumi.String("workflow"),
					Cname:      pulumi.String(project.PagesDomain),
				}
				// https_enforced is sent only when wanted. Any value set here,
				// false included, goes out with the create, and GitHub refuses
				// it before the domain has a certificate ("404 The certificate
				// does not exist yet"): that failed the rename's apply on
				// 2026-11-20, after Pages was already enabled.
				if project.PagesHTTPS {
					pagesArgs.HttpsEnforced = pulumi.Bool(true)
				}
				if _, err := github.NewRepositoryPages(ctx, project.Name+"-pages", pagesArgs,
					pulumi.DependsOn([]pulumi.Resource{repo}), pulumi.DeleteBeforeReplace(true)); err != nil {
					return err
				}
			}
		} else if project.Adopt != nil {
			var adoptErr error
			adoptedRepoRes, adoptErr = adoptRepository(ctx, project)
			if adoptErr != nil {
				return adoptErr
			}
		}

		// 1. Create a fresh ED25519 key pair for the export push. Keyed by
		//    StandaloneRepo (identical to Name for non-renamed projects): when an
		//    adopted mirror moves its ForceNew deploy key off a pre-rename redirect
		//    onto StandaloneRepo (deleteBeforeReplace: false), generating a fresh
		//    key pair avoids a GitHub 422 "key is already in use" collision with the
		//    old deploy key before it is deleted, while updating <PROJECT>_SYNC_SSH_KEY
		//    in the monorepo with the matching private half in the same apply.
		privateKey, err := tls.NewPrivateKey(ctx, fmt.Sprintf("%s-sync-key", project.StandaloneRepo), &tls.PrivateKeyArgs{
			Algorithm: pulumi.String("ED25519"),
		})
		if err != nil {
			return err
		}

		// 2. Install the PUBLIC half as a WRITE deploy key on the STANDALONE repo
		//    so the monorepo's export workflow can push to it.
		deployKeyArgs := &github.RepositoryDeployKeyArgs{
			Title:      pulumi.String("copybara-sync (write)"),
			Repository: pulumi.String(project.StandaloneRepo),
			Key:        privateKey.PublicKeyOpenssh,
			ReadOnly:   pulumi.Bool(false),
		}
		var deployKeyOpts []pulumi.ResourceOption
		if repo != nil {
			deployKeyArgs.Repository = repo.Name
			deployKeyOpts = append(deployKeyOpts, pulumi.DependsOn([]pulumi.Resource{repo}))
		} else if adoptedRepoRes != nil {
			deployKeyOpts = append(deployKeyOpts, pulumi.DependsOn([]pulumi.Resource{adoptedRepoRes}))
		}
		_, err = github.NewRepositoryDeployKey(ctx, fmt.Sprintf("%s-standalone-deploy-key", project.Name), deployKeyArgs, deployKeyOpts...)
		if err != nil {
			return err
		}

		// 3. Store the PRIVATE half as an Actions secret in the MONOREPO, where
		//    the export workflow reads it (<PROJECT>_SYNC_SSH_KEY).
		_, err = github.NewActionsSecret(ctx, fmt.Sprintf("%s-sync-ssh-key-secret", project.Name), &github.ActionsSecretArgs{
			Repository: pulumi.String(monorepoRepoName),
			SecretName: pulumi.String(fmt.Sprintf("%s_SYNC_SSH_KEY", prefix)),
			Value:      privateKey.PrivateKeyOpenssh,
		})
		if err != nil {
			return err
		}

		if project.HomebrewTapKey {
			if err := tapKey(ctx, project, repo); err != nil {
				return err
			}
		}

		if project.OneWay {
			// A one-way mirror is READ-ONLY: development happens in the monorepo
			// and Copybara mirrors the subtree out, so the standalone repo must
			// reject direct human pushes to its default branch. Codify that here
			// (previously click-ops) with classic branch protection requiring a
			// pull request — drift-corrected on every apply.
			//
			// CRITICAL: EnforceAdmins=false. The export + go.sum-tidy jobs push
			// over the WRITE deploy key provisioned above, and a deploy key
			// bypasses branch protection ONLY while "Include administrators" is
			// off (deploy keys carry admin context; GITHUB_TOKEN and App tokens do
			// NOT get this bypass — that asymmetry is exactly why the mirror-side
			// tidy push hit GH006). Flip this to true and the mirror sync AND
			// publishing break. Humans pushing over HTTPS/PAT are non-admin for
			// this rule and stay blocked — the one-way-mirror invariant we want.
			//
			// Pattern is "main": every synced standalone repo uses main as its
			// default branch.
			//
			// RepositoryId MUST be the repo's node ID, not its name. The provider
			// stores repository_id as the node ID; passing the name reads back as a
			// perpetual diff (name => node-id) that forces a REPLACE — illegal on a
			// freshly-imported resource. repo_config passes repo.NodeId for the same
			// reason; we resolve it with a LookupRepository since these mirror repos
			// are referenced by name only and never adopted as a Repository here.
			var repoNodeID pulumi.StringInput
			var bpOpts []pulumi.ResourceOption
			if repo != nil {
				repoNodeID = repo.NodeId
				bpOpts = append(bpOpts, pulumi.DependsOn([]pulumi.Resource{repo}))
			} else {
				mirrorRepo, err := github.LookupRepository(ctx, &github.LookupRepositoryArgs{
					Name: pulumi.StringRef(project.StandaloneRepo),
				})
				if err != nil {
					return err
				}
				repoNodeID = pulumi.String(mirrorRepo.NodeId)
				if !project.UnprotectedMirror {
					bpOpts = append(bpOpts, pulumi.Import(pulumi.ID(project.StandaloneRepo+":main")))
				}
			}

			// ADOPT via pulumi.Import (id "<repo>:main") for brownfield repos that
			// already carry the protection, or create natively for newly declared
			// repositories and for mirrors onboarded without one (UnprotectedMirror).
			_, err = github.NewBranchProtection(ctx, fmt.Sprintf("%s-mirror-readonly", project.Name), &github.BranchProtectionArgs{
				RepositoryId:      repoNodeID,
				Pattern:           pulumi.String("main"),
				EnforceAdmins:     pulumi.Bool(false),
				AllowsForcePushes: pulumi.Bool(false),
				AllowsDeletions:   pulumi.Bool(false),
				RequiredPullRequestReviews: github.BranchProtectionRequiredPullRequestReviewArray{
					&github.BranchProtectionRequiredPullRequestReviewArgs{
						RequiredApprovingReviewCount: pulumi.Int(0),
					},
				},
			}, bpOpts...)
			if err != nil {
				return err
			}
		}

		if !project.OneWay { // one-way export has no import-back dispatch workflow
			// 4. Place the GitHub App dispatch credentials as Actions secrets in the
			//    STANDALONE repo, where its dispatch workflow reads them to fire a
			//    repository_dispatch back into the monorepo (the import trigger).
			//    Uses the shared sync App creds (syncAppCreds); the App is created manually.
			//    Repository on github.ActionsSecret updates in place when a mirror is renamed.
			var dispatchOpts []pulumi.ResourceOption
			if adoptedRepoRes != nil {
				dispatchOpts = append(dispatchOpts, pulumi.DependsOn([]pulumi.Resource{adoptedRepoRes}))
			}
			_, err = github.NewActionsSecret(ctx, fmt.Sprintf("%s-dispatch-app-id-secret", project.Name), &github.ActionsSecretArgs{
				Repository: pulumi.String(project.StandaloneRepo),
				SecretName: pulumi.String(fmt.Sprintf("%s_DISPATCH_APP_ID", prefix)),
				Value:      appID,
			}, dispatchOpts...)
			if err != nil {
				return err
			}

			_, err = github.NewActionsSecret(ctx, fmt.Sprintf("%s-dispatch-app-private-key-secret", project.Name), &github.ActionsSecretArgs{
				Repository: pulumi.String(project.StandaloneRepo),
				SecretName: pulumi.String(fmt.Sprintf("%s_DISPATCH_APP_PRIVATE_KEY", prefix)),
				Value:      appKey,
			}, dispatchOpts...)
			if err != nil {
				return err
			}
		}

		if project.StandaloneRepo == vitruvianCodeRepoName && adoptedRepoRes != nil {
			if err := vitruvianCodeReleaseEnvironment(ctx, adoptedRepoRes); err != nil {
				return err
			}
		}
	}

	// Monorepo-side App credentials for the Dependabot reconcile + auto-merge
	// automation (docs/archive/planning/2026-05-26-centralized-dependabot-design.md).
	// Dependabot-triggered workflow runs cannot read normal Actions secrets, so
	// the App id/key are placed as a Dependabot secret; the Actions-secret twins
	// cover any non-Dependabot-context step. Both reuse the single sync App.
	_, err := github.NewDependabotSecret(ctx, "monorepo-sync-app-id-dependabot", &github.DependabotSecretArgs{
		Repository: pulumi.String(monorepoRepoName),
		SecretName: pulumi.String("SYNC_APP_ID"),
		Value:      appID,
	})
	if err != nil {
		return err
	}
	_, err = github.NewDependabotSecret(ctx, "monorepo-sync-app-key-dependabot", &github.DependabotSecretArgs{
		Repository: pulumi.String(monorepoRepoName),
		SecretName: pulumi.String("SYNC_APP_PRIVATE_KEY"),
		Value:      appKey,
	})
	if err != nil {
		return err
	}
	_, err = github.NewActionsSecret(ctx, "monorepo-sync-app-id-actions", &github.ActionsSecretArgs{
		Repository: pulumi.String(monorepoRepoName),
		SecretName: pulumi.String("SYNC_APP_ID"),
		Value:      appID,
	})
	if err != nil {
		return err
	}
	_, err = github.NewActionsSecret(ctx, "monorepo-sync-app-key-actions", &github.ActionsSecretArgs{
		Repository: pulumi.String(monorepoRepoName),
		SecretName: pulumi.String("SYNC_APP_PRIVATE_KEY"),
		Value:      appKey,
	})
	if err != nil {
		return err
	}

	return nil
}

// tapKey gives a mirror's release workflow a key that writes the Homebrew tap
// and nothing else: a fresh ED25519 pair, the public half a WRITE deploy key
// on the tap (whose main has no branch protection, so a deploy key pushes),
// the private half HOMEBREW_TAP_DEPLOY_KEY in the standalone repo. Rotating it
// is replacing the tls resource, as for the export key (docs/admin/copybara-sync.md).
func tapKey(ctx *pulumi.Context, project syncedProject, repo *github.Repository) error {
	key, err := tls.NewPrivateKey(ctx, fmt.Sprintf("%s-homebrew-tap-key", project.Name), &tls.PrivateKeyArgs{
		Algorithm: pulumi.String("ED25519"),
	})
	if err != nil {
		return err
	}
	_, err = github.NewRepositoryDeployKey(ctx, fmt.Sprintf("%s-homebrew-tap-deploy-key", project.Name), &github.RepositoryDeployKeyArgs{
		Title:      pulumi.String(project.StandaloneRepo + " release (write)"),
		Repository: pulumi.String(homebrewTapRepo),
		Key:        key.PublicKeyOpenssh,
		ReadOnly:   pulumi.Bool(false),
	})
	if err != nil {
		return err
	}
	secretArgs := &github.ActionsSecretArgs{
		Repository: pulumi.String(project.StandaloneRepo),
		SecretName: pulumi.String("HOMEBREW_TAP_DEPLOY_KEY"),
		Value:      key.PrivateKeyOpenssh,
	}
	var opts []pulumi.ResourceOption
	if repo != nil {
		secretArgs.Repository = repo.Name
		opts = append(opts, pulumi.DependsOn([]pulumi.Resource{repo}))
	}
	_, err = github.NewActionsSecret(ctx, fmt.Sprintf("%s-homebrew-tap-key-secret", project.Name), secretArgs, opts...)
	return err
}

// adoptRepository brings an existing standalone mirror repository under Pulumi
// management without altering live settings or rewiring its existing deploy-key
// dependencies. Protect blocks accidental replacement or deletion when a follow-up
// change renames the repository in place; IgnoreChanges covers deprecated,
// inapplicable (mergeCommit* when allowMergeCommit is false), and org-governed
// fields while keeping name, description, and topics under Pulumi control.
func adoptRepository(ctx *pulumi.Context, project syncedProject) (*github.Repository, error) {
	a := project.Adopt
	importID := a.ImportID
	if importID == "" {
		importID = project.StandaloneRepo
	}
	// Logical name is project.Name (keeping the URN github:index/repository:Repository::nexus-agent
	// across an in-place rename), Args.Name sets the live GitHub repository name,
	// and Import keeps the original state ID (importID) recorded at adoption time so
	// Pulumi does not attempt to re-import an already-managed repository.
	return github.NewRepository(
		ctx,
		project.Name,
		&github.RepositoryArgs{
			Name:                     pulumi.String(project.StandaloneRepo),
			Description:              pulumi.String(a.Description),
			Visibility:               pulumi.String(a.Visibility),
			DeleteBranchOnMerge:      pulumi.Bool(a.DeleteBranchOnMerge),
			HasIssues:                pulumi.Bool(a.HasIssues),
			HasProjects:              pulumi.Bool(a.HasProjects),
			HasWiki:                  pulumi.Bool(a.HasWiki),
			HasDiscussions:           pulumi.Bool(a.HasDiscussions),
			AllowSquashMerge:         pulumi.Bool(a.AllowSquashMerge),
			AllowMergeCommit:         pulumi.Bool(a.AllowMergeCommit),
			AllowRebaseMerge:         pulumi.Bool(a.AllowRebaseMerge),
			AllowAutoMerge:           pulumi.Bool(a.AllowAutoMerge),
			AllowUpdateBranch:        pulumi.Bool(a.AllowUpdateBranch),
			AllowForking:             pulumi.Bool(a.AllowForking),
			IsTemplate:               pulumi.Bool(a.IsTemplate),
			Archived:                 pulumi.Bool(a.Archived),
			WebCommitSignoffRequired: pulumi.Bool(a.WebCommitSignoffRequired),
			SquashMergeCommitTitle:   pulumi.String(a.SquashMergeCommitTitle),
			SquashMergeCommitMessage: pulumi.String(a.SquashMergeCommitMessage),
			Topics:                   pulumi.ToStringArray(a.Topics),
		},
		pulumi.Import(pulumi.ID(importID)),
		pulumi.Protect(true),
		pulumi.IgnoreChanges([]string{
			"hasDownloads",
			"homepageUrl",
			"mergeCommitMessage",
			"mergeCommitTitle",
			"pages",
			"securityAndAnalysis",
			"template",
			"vulnerabilityAlerts",
		}),
	)
}
