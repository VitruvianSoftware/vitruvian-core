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

// Command teslactl sets up access to a Tesla and serves it to AI agents over
// MCP. Run `teslactl help` for the steps.
package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/exec"
	"os/signal"
	"runtime"
	"strings"
	"time"

	"github.com/modelcontextprotocol/go-sdk/mcp"
	"golang.org/x/term"

	"github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/tesla"
)

const usage = `teslactl %s: control a Tesla from a terminal or an AI agent.

One-time setup, in order:
  keygen    Create the command-signing key, so it can be hosted before the app exists.
  setup     --client-id ID --domain HOST [--region na|eu|cn] [--vin VIN]
            Save the app settings and create the command-signing key.
  register  Tell Tesla which domain holds the public key (needs TESLA_CLIENT_SECRET).
  login     Sign in to Tesla in the browser (needs TESLA_CLIENT_SECRET).
  pair      Print the link that adds the key to the car.
  doctor    Check every step above.

Agents:
  install   [--agents claude-code,antigravity,opencode,codex,claude-desktop,gemini] [--command PATH]
            Add the plugin (skills and this MCP server) to every agent found.
  uninstall [--agents ...]   Take it out again.

Everyday:
  status    [--vin VIN] [--wake]   Print the car's state.
  call      <tool> [json]          Run one MCP tool and print its JSON result.
  mcp       Serve the tools to an agent over stdio.
  version   Print the version.

Files live in %s.
`

func main() {
	paths, err := tesla.DefaultPaths()
	if err != nil {
		fail(err)
	}
	args := os.Args[1:]
	if len(args) == 0 {
		fmt.Printf(usage, tesla.Version, paths.Dir)
		os.Exit(2)
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()

	cmd, rest := args[0], args[1:]
	switch cmd {
	case "keygen":
		err = runKeygen(paths, rest, os.Stdout)
	case "setup":
		err = runSetup(paths, rest)
	case "register":
		err = runRegister(ctx, paths)
	case "login":
		err = runLogin(ctx, paths)
	case "pair":
		err = runPair(paths)
	case "doctor":
		err = runDoctor(ctx, paths)
	case "status":
		err = runStatus(ctx, paths, rest)
	case "call":
		err = runCall(ctx, paths, rest, os.Stdout)
	case "mcp":
		err = runMCP(ctx, paths)
	case "install":
		err = runAgents(ctx, paths, rest, false, os.Stdout)
	case "uninstall":
		err = runAgents(ctx, paths, rest, true, os.Stdout)
	case "version", "--version", "-v":
		fmt.Printf("teslactl %s (go)\n", tesla.Version)
	case "help", "--help", "-h":
		fmt.Printf(usage, tesla.Version, paths.Dir)
	default:
		fmt.Fprintf(os.Stderr, "unknown command %q\n\n", cmd)
		fmt.Fprintf(os.Stderr, usage, tesla.Version, paths.Dir)
		os.Exit(2)
	}
	if err != nil {
		fail(err)
	}
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, "teslactl:", err)
	os.Exit(1)
}

func runSetup(paths tesla.Paths, args []string) error {
	cfg, err := tesla.LoadConfig(paths)
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	fs := flag.NewFlagSet("setup", flag.ContinueOnError)
	clientID := fs.String("client-id", cfg.ClientID, "client id from developer.tesla.com")
	domain := fs.String("domain", cfg.Domain, "domain that will host the public key, e.g. example.com")
	region := fs.String("region", string(orDefault(cfg.Region, tesla.RegionNA)), "na, eu or cn")
	vin := fs.String("vin", cfg.VIN, "default car (optional)")
	port := fs.Int("port", cfg.RedirectPort, fmt.Sprintf("login callback port (default %d)", tesla.DefaultRedirectPort))
	if err := fs.Parse(args); err != nil {
		return err
	}
	cfg = tesla.Config{
		ClientID: strings.TrimSpace(*clientID), Domain: strings.ToLower(strings.TrimSpace(*domain)),
		Region: tesla.Region(*region), VIN: strings.ToUpper(strings.TrimSpace(*vin)), RedirectPort: *port,
	}
	if err := cfg.Validate(); err != nil {
		return err
	}
	if err := tesla.SaveConfig(paths, cfg); err != nil {
		return err
	}
	created, err := tesla.EnsureKeyPair(paths)
	if err != nil {
		return err
	}
	fmt.Printf("Saved %s\n", paths.Config())
	if created {
		fmt.Printf("Created the command key %s (keep it private: it can unlock the car once paired)\n", paths.PrivateKey())
	} else {
		fmt.Printf("Kept the existing command key %s\n", paths.PrivateKey())
	}
	fmt.Printf(`
Next:
  1. On developer.tesla.com, make sure the app allows the redirect URI
       %s
     and the origin https://%s
  2. Make sure %s is served at
       %s
     (skip if you hosted it after `+"`teslactl keygen`"+`)
  3. export TESLA_CLIENT_SECRET=...   (from the same app page)
     teslactl register
     teslactl login
  4. teslactl pair, and open the link on the phone with the Tesla app.
`, cfg.RedirectURI(), cfg.Domain, paths.PublicKey(), cfg.PublicKeyURL())
	return nil
}

// runKeygen creates the command key on its own. The key does not depend on the
// client id, and Tesla's registration checks the hosted public key, so making
// it first lets the key go up while the developer app is still being created.
// It never replaces an existing key: that would unpair the car.
func runKeygen(paths tesla.Paths, args []string, out io.Writer) error {
	if len(args) > 0 {
		return fmt.Errorf("keygen takes no arguments (got %q); the domain is set later with `teslactl setup`", strings.Join(args, " "))
	}
	created, err := tesla.EnsureKeyPair(paths)
	if err != nil {
		return err
	}
	if created {
		fmt.Fprintf(out, "Created the command key %s (keep it private: it can unlock the car once paired)\n", paths.PrivateKey())
	} else {
		fmt.Fprintf(out, "Kept the existing command key %s\n", paths.PrivateKey())
	}
	fmt.Fprintf(out, "Host %s at https://<domain>/.well-known/appspecific/com.tesla.3p.public-key.pem\n", paths.PublicKey())
	return nil
}

func orDefault(r, d tesla.Region) tesla.Region {
	if r == "" {
		return d
	}
	return r
}

func loadConfig(paths tesla.Paths) (tesla.Config, error) {
	cfg, err := tesla.LoadConfig(paths)
	if errors.Is(err, os.ErrNotExist) {
		return cfg, errors.New("not set up yet: run `teslactl setup --client-id ... --domain ...`")
	}
	if err != nil {
		return cfg, err
	}
	return cfg, cfg.Validate()
}

// clientSecret reads the app secret from TESLA_CLIENT_SECRET or asks for it.
// It is used once per login or registration and never saved.
func clientSecret() (string, error) {
	if s := strings.TrimSpace(os.Getenv("TESLA_CLIENT_SECRET")); s != "" {
		return s, nil
	}
	if !term.IsTerminal(int(os.Stdin.Fd())) {
		return "", errors.New("set TESLA_CLIENT_SECRET to the client secret from developer.tesla.com")
	}
	fmt.Fprint(os.Stderr, "Client secret from developer.tesla.com (not echoed, not saved): ")
	b, err := term.ReadPassword(int(os.Stdin.Fd()))
	fmt.Fprintln(os.Stderr)
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(b)), nil
}

func fleetFor(cfg tesla.Config, token func(context.Context) (string, error)) (*tesla.Fleet, error) {
	base, err := cfg.Region.FleetBaseURL()
	if err != nil {
		return nil, err
	}
	return &tesla.Fleet{BaseURL: base, Token: token}, nil
}

func tokenStore(cfg tesla.Config, paths tesla.Paths) *tesla.TokenStore {
	return &tesla.TokenStore{Config: cfg, Path: paths.Tokens()}
}

func runRegister(ctx context.Context, paths tesla.Paths) error {
	cfg, err := loadConfig(paths)
	if err != nil {
		return err
	}
	if err := checkHostedKey(ctx, cfg, paths); err != nil {
		return fmt.Errorf("tesla checks the hosted key during registration, so fix this first: %w", err)
	}
	secret, err := clientSecret()
	if err != nil {
		return err
	}
	tok, err := tesla.OAuth{}.PartnerToken(ctx, cfg, secret)
	if err != nil {
		return err
	}
	fleet, err := fleetFor(cfg, func(context.Context) (string, error) { return tok, nil })
	if err != nil {
		return err
	}
	if err := fleet.RegisterPartner(ctx, cfg.Domain); err != nil {
		return err
	}
	fmt.Printf("Registered %s with Tesla in region %s.\n", cfg.Domain, orDefault(cfg.Region, tesla.RegionNA))
	return nil
}

func runLogin(ctx context.Context, paths tesla.Paths) error {
	cfg, err := loadConfig(paths)
	if err != nil {
		return err
	}
	secret, err := clientSecret()
	if err != nil {
		return err
	}
	state, err := tesla.NewState()
	if err != nil {
		return err
	}
	pkce, err := tesla.NewPKCE()
	if err != nil {
		return err
	}
	port := cfg.RedirectPort
	if port == 0 {
		port = tesla.DefaultRedirectPort
	}
	ln, err := net.Listen("tcp", fmt.Sprintf("127.0.0.1:%d", port))
	if err != nil {
		return fmt.Errorf("listening for the login callback on port %d: %w", port, err)
	}
	codes := make(chan string, 1)
	errs := make(chan error, 1)
	srv := &http.Server{ReadHeaderTimeout: 10 * time.Second, Handler: callbackHandler(state, codes, errs)}
	go func() { _ = srv.Serve(ln) }()
	defer func() { _ = srv.Close() }()

	loginURL := tesla.OAuth{}.LoginURL(cfg, state, pkce)
	fmt.Printf("Opening Tesla sign-in. If no browser opens, visit:\n\n  %s\n\nWaiting for the sign-in to finish...\n", loginURL)
	openBrowser(loginURL)

	var code string
	select {
	case code = <-codes:
	case err := <-errs:
		return err
	case <-time.After(10 * time.Minute):
		return errors.New("timed out waiting for the Tesla sign-in")
	case <-ctx.Done():
		return ctx.Err()
	}
	tok, err := tesla.OAuth{}.Exchange(ctx, cfg, secret, code, pkce)
	if err != nil {
		return err
	}
	if err := tesla.SaveToken(paths.Tokens(), tok); err != nil {
		return err
	}
	fmt.Printf("Saved the login to %s\n", paths.Tokens())

	fleet, err := fleetFor(cfg, tokenStore(cfg, paths).AccessToken)
	if err != nil {
		return err
	}
	cars, err := fleet.Vehicles(ctx)
	if err != nil {
		return fmt.Errorf("signed in, but listing cars failed: %w", err)
	}
	for _, c := range cars {
		fmt.Printf("  %s  %s  (%s)\n", c.VIN, c.DisplayName, c.State)
	}
	if cfg.VIN == "" && len(cars) == 1 {
		cfg.VIN = cars[0].VIN
		if err := tesla.SaveConfig(paths, cfg); err != nil {
			return err
		}
		fmt.Printf("Made %s the default car.\n", cfg.VIN)
	}
	return nil
}

// callbackHandler answers Tesla's redirect after sign-in. Only a request that
// echoes this login's state counts, success or error alike: anything else on
// the machine can reach a localhost port, and must not be able to end or
// steer the login. The first answer wins; later hits never block.
func callbackHandler(state string, codes chan<- string, errs chan<- error) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/callback" {
			http.NotFound(w, r)
			return
		}
		q := r.URL.Query()
		if q.Get("state") != state {
			http.Error(w, "This sign-in link is not the one teslactl started.", http.StatusBadRequest)
			return
		}
		w.Header().Set("Content-Type", "text/plain; charset=utf-8")
		switch {
		case q.Get("error") != "":
			fmt.Fprintf(w, "Tesla sign-in failed: %s. You can close this tab.", q.Get("error"))
			select {
			case errs <- fmt.Errorf("tesla sign-in failed: %s %s", q.Get("error"), q.Get("error_description")):
			default:
			}
		case q.Get("code") == "":
			http.Error(w, "Missing code.", http.StatusBadRequest)
		default:
			fmt.Fprint(w, "Signed in to Tesla. You can close this tab and go back to the terminal.")
			select {
			case codes <- q.Get("code"):
			default:
			}
		}
	})
}

func openBrowser(url string) {
	var cmd *exec.Cmd
	switch runtime.GOOS {
	case "darwin":
		cmd = exec.Command("open", url)
	case "linux":
		cmd = exec.Command("xdg-open", url)
	default:
		return
	}
	_ = cmd.Start()
}

func runPair(paths tesla.Paths) error {
	cfg, err := loadConfig(paths)
	if err != nil {
		return err
	}
	fmt.Printf(`Open this link on the phone that has the Tesla app signed in to the car's account:

  %s

The app asks you to approve a key named for %s. Approve it while you are near the car.
Then run teslactl doctor to confirm.
`, cfg.PairingURL(), cfg.Domain)
	return nil
}

// checkHostedKey fetches the public key from the domain and compares it with
// the local one.
func checkHostedKey(ctx context.Context, cfg tesla.Config, paths tesla.Paths) error {
	local, err := tesla.PublicKeyPEM(paths)
	if err != nil {
		return fmt.Errorf("no local key (run `teslactl setup`): %w", err)
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, cfg.PublicKeyURL(), nil)
	if err != nil {
		return err
	}
	resp, err := (&http.Client{Timeout: 15 * time.Second}).Do(req)
	if err != nil {
		return fmt.Errorf("fetching %s: %w", cfg.PublicKeyURL(), err)
	}
	defer func() { _ = resp.Body.Close() }()
	body, _ := io.ReadAll(io.LimitReader(resp.Body, 64<<10))
	if resp.StatusCode != http.StatusOK {
		return fmt.Errorf("%s answered %s; publish %s there", cfg.PublicKeyURL(), resp.Status, paths.PublicKey())
	}
	if !bytes.Equal(bytes.TrimSpace(body), bytes.TrimSpace(local)) {
		return fmt.Errorf("the key at %s is not this machine's key (%s)", cfg.PublicKeyURL(), paths.PublicKey())
	}
	return nil
}

func runDoctor(ctx context.Context, paths tesla.Paths) error {
	failed := false
	check := func(name string, err error) bool {
		if err != nil {
			failed = true
			fmt.Printf("  ✗ %s: %v\n", name, err)
			return false
		}
		fmt.Printf("  ✓ %s\n", name)
		return true
	}
	fmt.Printf("teslactl %s, files in %s\n", tesla.Version, paths.Dir)
	cfg, err := loadConfig(paths)
	if !check("config", err) {
		return errors.New("fix the config first")
	}
	_, err = os.Stat(paths.PrivateKey())
	check("command key", err)
	check("public key hosted at "+cfg.PublicKeyURL(), checkHostedKey(ctx, cfg, paths))

	store := tokenStore(cfg, paths)
	_, err = store.AccessToken(ctx)
	if !check("Tesla login", err) {
		return errors.New("some checks failed")
	}
	fleet, err := fleetFor(cfg, store.AccessToken)
	if err != nil {
		return err
	}
	cars, err := fleet.Vehicles(ctx)
	if check(fmt.Sprintf("Fleet API (%d cars)", len(cars)), err) {
		vin := cfg.VIN
		if vin == "" && len(cars) == 1 {
			vin = cars[0].VIN
		}
		if vin != "" {
			paired, known, err := fleet.KeyPaired(ctx, vin)
			switch {
			case err != nil:
				check("key paired with "+vin, err)
			case !known:
				fmt.Printf("  ? key paired with %s: Tesla did not say; try `teslactl status --wake` then a harmless command such as flash_lights\n", vin)
			case !paired:
				check("key paired with "+vin, errors.New("not yet: run `teslactl pair` and approve the key in the Tesla app"))
			default:
				check("key paired with "+vin, nil)
			}
		}
	}
	if failed {
		return errors.New("some checks failed")
	}
	fmt.Println("All good.")
	return nil
}

func runStatus(ctx context.Context, paths tesla.Paths, args []string) error {
	fs := flag.NewFlagSet("status", flag.ContinueOnError)
	vin := fs.String("vin", "", "car to read (default: the configured car)")
	wake := fs.Bool("wake", false, "wake the car if it is asleep")
	if err := fs.Parse(args); err != nil {
		return err
	}
	return callTool(ctx, paths, "get_vehicle_status", map[string]any{"vin": *vin, "wake": *wake}, os.Stdout)
}

func runCall(ctx context.Context, paths tesla.Paths, args []string, out io.Writer) error {
	if len(args) == 0 || len(args) > 2 {
		return errors.New("usage: teslactl call <tool> [json-object]")
	}
	tool := strings.TrimSpace(args[0])
	if tool == "" {
		return errors.New("usage: teslactl call <tool> [json-object]")
	}
	toolArgs := map[string]any{}
	if len(args) == 2 {
		raw := strings.TrimSpace(args[1])
		if raw != "" {
			var parsed any
			if err := json.Unmarshal([]byte(raw), &parsed); err != nil {
				return fmt.Errorf("invalid JSON arguments: %w", err)
			}
			obj, ok := parsed.(map[string]any)
			if !ok || obj == nil {
				return errors.New("arguments must be a JSON object")
			}
			toolArgs = obj
		}
	}
	return callTool(ctx, paths, tool, toolArgs, out)
}

func callTool(ctx context.Context, paths tesla.Paths, tool string, args map[string]any, out io.Writer) error {
	srv, err := newServer(paths)
	if err != nil {
		return err
	}
	client := mcp.NewClient(&mcp.Implementation{Name: "teslactl"}, nil)
	ct, st := mcp.NewInMemoryTransports()
	ss, err := srv.MCP().Connect(ctx, st, nil)
	if err != nil {
		return err
	}
	defer func() { _ = ss.Close() }()
	cs, err := client.Connect(ctx, ct, nil)
	if err != nil {
		return err
	}
	defer func() { _ = cs.Close() }()
	res, err := cs.CallTool(ctx, &mcp.CallToolParams{Name: tool, Arguments: args})
	if err != nil {
		return err
	}
	if res.IsError {
		for _, c := range res.Content {
			if t, ok := c.(*mcp.TextContent); ok {
				return errors.New(t.Text)
			}
		}
		return fmt.Errorf("%s failed", tool)
	}
	if res.StructuredContent != nil {
		encoded, err := json.MarshalIndent(res.StructuredContent, "", "  ")
		if err != nil {
			return err
		}
		_, err = fmt.Fprintln(out, string(encoded))
		return err
	}
	for _, c := range res.Content {
		if t, ok := c.(*mcp.TextContent); ok {
			if _, err := fmt.Fprintln(out, t.Text); err != nil {
				return err
			}
		}
	}
	return nil
}

// newServer wires the tools. It works before setup too, so an agent can call
// get_setup_status and explain what is missing.
//
// It reads the config on every call rather than once at start, so a server
// that an agent launched before `teslactl setup` or `login` picks the new
// settings up without a restart, and a broken config file is reported by the
// call that needs it instead of stopping the server.
func newServer(paths tesla.Paths) (*tesla.Server, error) {
	current := func() (tesla.Config, error) {
		cfg, err := tesla.LoadConfig(paths)
		if errors.Is(err, os.ErrNotExist) {
			return cfg, errors.New("not set up yet: run `teslactl setup --client-id ... --domain ...` in a terminal")
		}
		if err != nil {
			return cfg, err
		}
		if err := cfg.Validate(); err != nil {
			return cfg, fmt.Errorf("not set up: %w", err)
		}
		return cfg, nil
	}
	store := &tesla.TokenStore{LoadConfig: current, Path: paths.Tokens()}
	token := func(ctx context.Context) (string, error) {
		if _, err := current(); err != nil {
			return "", err
		}
		return store.AccessToken(ctx)
	}
	return &tesla.Server{
		Fleet: &tesla.Fleet{Token: token, WakeLog: paths.Wakes(), BaseURLFunc: func() (string, error) {
			cfg, err := current()
			if err != nil {
				return "", err
			}
			return cfg.Region.FleetBaseURL()
		}},
		Commander: &tesla.SignedCommander{Paths: paths, Token: token},
		Audit:     &tesla.Audit{Path: paths.Audit()},
		DefaultVINFunc: func() string {
			cfg, _ := tesla.LoadConfig(paths)
			return cfg.VIN
		},
		Setup: func() tesla.SetupReport { return tesla.CheckSetup(paths) },
	}, nil
}

func runMCP(ctx context.Context, paths tesla.Paths) error {
	srv, err := newServer(paths)
	if err != nil {
		return err
	}
	return srv.MCP().Run(ctx, &mcp.StdioTransport{})
}
