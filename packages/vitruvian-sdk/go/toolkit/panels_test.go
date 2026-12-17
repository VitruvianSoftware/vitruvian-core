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

package toolkit_test

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"
	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit/ui"
)

// A tool that draws: its panels opened, acted in, rendered to and closed,
// and a web panel's calls, against the same link of two buffers. These are
// the Swift kit's PanelTests, one for one.

func (b *bench) open(panel string, id int) *bench {
	return b.app(`{"jsonrpc":"2.0","id":` + strconv.Itoa(id) + `,"method":"ui/open","params":{"panel":"` + panel + `"}}`)
}

func (b *bench) tap(panel, block string, id int) *bench {
	return b.app(`{"jsonrpc":"2.0","id":` + strconv.Itoa(id) + `,"method":"ui/event","params":{"panel":"` + panel +
		`","block":"` + block + `","event":"tap"}}`)
}

func (b *bench) close(panel string) *bench {
	return b.app(`{"jsonrpc":"2.0","method":"ui/close","params":{"panel":"` + panel + `"}}`)
}

func pressed(count int) toolkit.UITree {
	return ui.Tree(ui.Text("Pressed " + strconv.Itoa(count) + " times"))
}

func TestAPanelIsOpenedActedInAndClosed(t *testing.T) {
	b := (&bench{}).helloOffering(`["1","2"]`).open("counter", 2).tap("counter", "add", 3).
		tap("counter", "nothing", 4).close("counter").goodbye()
	tool := b.tool()
	count := 0
	var seen []toolkit.PanelEvent
	handle := tool.Panel("counter",
		func(app *toolkit.App, panel *toolkit.PanelHandle) (*toolkit.UITree, error) {
			page := pressed(count)
			return &page, nil
		},
		func(app *toolkit.App, panel *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			seen = append(seen, event)
			if event.Block != "add" {
				return toolkit.Keep(), nil
			}
			count++
			return toolkit.Page(pressed(count)), nil
		})
	if status := tool.Serve(); status != 0 {
		t.Fatalf("status %d", status)
	}
	same(t, b.lines(t),
		`{"jsonrpc":"2.0","id":"hello","result":{"protocolVersion":"2","toolVersion":"9.9.9"}}`,
		`{"jsonrpc":"2.0","id":2,"result":{"tree":{"blocks":[{"type":"text","text":"Pressed 0 times"}]}}}`,
		`{"jsonrpc":"2.0","id":3,"result":{"tree":{"blocks":[{"type":"text","text":"Pressed 1 times"}]}}}`,
		`{"jsonrpc":"2.0","id":4,"result":{"keep":true}}`)
	wanted := []toolkit.PanelEvent{{Block: "add", Kind: "tap"}, {Block: "nothing", Kind: "tap"}}
	if !reflect.DeepEqual(seen, wanted) {
		t.Errorf("seen %v, wanted %v", seen, wanted)
	}
	if handle.IsOpen() {
		t.Errorf("ui/close closes it")
	}
}

func TestAPageIsSentUnpromptedOnlyWhileThePanelIsOpen(t *testing.T) {
	b := (&bench{}).helloOffering(`["1","2"]`).run("refresh", 2).open("counter", 3).run("refresh", 4).
		close("counter").run("refresh", 5).goodbye()
	tool := b.tool()
	var sent []bool
	panel := tool.Panel("counter", func(app *toolkit.App, panel *toolkit.PanelHandle) (*toolkit.UITree, error) {
		page := ui.Tree(ui.Heading("Counter"))
		return &page, nil
	}, nil)
	tool.Command("refresh", func(ctx context.Context, app *toolkit.App) error {
		sent = append(sent, panel.Render(ui.Tree(ui.Text("Later"))))
		return nil
	})
	tool.Serve()
	if !reflect.DeepEqual(sent, []bool{false, true, false}) {
		t.Errorf("render sends nothing for a panel that is not open: %v", sent)
	}
	var renders []any
	for _, line := range b.lines(t) {
		if message, ok := line.(map[string]any); ok && message["method"] == "ui/render" {
			renders = append(renders, line)
		}
	}
	same(t, renders,
		`{"jsonrpc":"2.0","method":"ui/render","params":{"panel":"counter","tree":{"blocks":[{"type":"text","text":"Later"}]}}}`)
}

func TestWhatIsNotAPanelOfTheToolsIsRefused(t *testing.T) {
	b := (&bench{}).helloOffering(`["1","2"]`).open("nowhere", 2).tap("counter", "add", 3).goodbye()
	tool := b.tool()
	tool.Panel("counter", func(app *toolkit.App, panel *toolkit.PanelHandle) (*toolkit.UITree, error) {
		return nil, nil
	}, nil)
	tool.Serve()
	same(t, b.lines(t)[1:],
		`{"jsonrpc":"2.0","id":2,"error":{"code":-32602,"message":"no such panel"}}`,
		`{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"the panel is not open"}}`)
}

func TestAnAnswerMayOpenAWindowOrReplyAndTheBadgeIsARequest(t *testing.T) {
	b := (&bench{}).helloOffering(`["1","2"]`).open("deploys", 2).tap("deploys", "log", 3).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).goodbye()
	tool := b.tool()
	tool.Panel("deploys",
		func(app *toolkit.App, panel *toolkit.PanelHandle) (*toolkit.UITree, error) {
			return nil, panel.Badge(2, false)
		},
		func(app *toolkit.App, panel *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			return toolkit.OpenWindow("log"), nil
		})
	tool.Serve()
	same(t, b.lines(t)[1:],
		`{"jsonrpc":"2.0","id":1,"method":"ui/badge","params":{"count":2}}`,
		`{"jsonrpc":"2.0","id":2,"result":{}}`,
		`{"jsonrpc":"2.0","id":3,"result":{"open":"log"}}`)
}

func TestAWebPanelsCallsAreTheToolsOwnOrPassedToTheApp(t *testing.T) {
	bridge := func(id int, call string) string {
		return `{"jsonrpc":"2.0","id":` + strconv.Itoa(id) +
			`,"method":"ui/event","params":{"panel":"dashboard","event":"bridge","value":` + call + `}}`
	}
	b := (&bench{}).helloOffering(`["1","2"]`).open("dashboard", 2).
		app(bridge(3, `{"method":"notify/hud","params":{"icon":"checkmark","message":"Saved"}}`)).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).
		app(bridge(4, `{"method":"tool/count","params":{"by":2}}`)).
		app(bridge(5, `{"method":"tool/other"}`)).
		app(bridge(6, `{"method":"initialize"}`)).
		goodbye()
	tool := b.tool()
	panel := tool.Panel("dashboard", func(app *toolkit.App, panel *toolkit.PanelHandle) (*toolkit.UITree, error) {
		return nil, nil
	}, nil)
	panel.OnCall = func(app *toolkit.App, method string, params any) (any, error) {
		if method != "tool/count" {
			return nil, &toolkit.Error{Code: -32601, Message: "method not found"}
		}
		return map[string]any{"count": params.(map[string]any)["by"]}, nil
	}
	tool.Serve()
	// A request of the app's is asked of the app as the tool's own; a
	// method of the tool's goes to OnCall.
	same(t, b.lines(t)[2:],
		`{"jsonrpc":"2.0","id":1,"method":"notify/hud","params":{"icon":"checkmark","message":"Saved"}}`,
		`{"jsonrpc":"2.0","id":3,"result":{"reply":{}}}`,
		`{"jsonrpc":"2.0","id":4,"result":{"reply":{"count":2}}}`,
		`{"jsonrpc":"2.0","id":5,"error":{"code":-32601,"message":"method not found"}}`,
		`{"jsonrpc":"2.0","id":6,"error":{"code":-32601,"message":"method not found"}}`)
}

func TestAPageIsWrittenAsTheBlocksItHolds(t *testing.T) {
	count := 12
	rows := []string{"web", "api"}
	blocks := []toolkit.UIBlock{
		ui.Heading("Counter"),
		ui.Text("Pressed "+strconv.Itoa(count)+" times", ui.TextOptions{Style: ui.Secondary}),
		ui.Button("add", "Add one", ui.ButtonOptions{Style: ui.Prominent}),
		ui.If(count > 9, ui.Text("That is a lot", ui.TextOptions{Style: ui.Caption})),
		ui.If(count > 99, ui.Divider()),
		ui.If(count <= 99, ui.Spacer(4)),
	}
	for _, name := range rows {
		blocks = append(blocks, ui.Row(name, ui.RowOptions{ID: name}))
	}
	blocks = append(blocks,
		ui.List("deploys", []toolkit.UIListRow{{ID: "web", Title: "web 1.42.0"}}),
		ui.Toggle("notify", "Tell me", true),
		ui.Field("name", ui.FieldOptions{Title: "Name", Placeholder: "Type and press Return"}),
		ui.Progress(0.5),
		ui.Image("ui/logo.png", ui.ImageOptions{Alt: "Logo"}),
		ui.Link("Dashboard", "https://example.com"))
	page := ui.Tree(blocks...)
	var types, ids []string
	for _, block := range page.Blocks {
		types = append(types, block.Type)
		if block.ID != nil {
			ids = append(ids, *block.ID)
		}
	}
	wantedTypes := []string{
		"heading", "text", "button", "text", "spacer", "row", "row", "list", "toggle", "field",
		"progress", "image", "link",
	}
	if !reflect.DeepEqual(types, wantedTypes) {
		t.Errorf("types %v", types)
	}
	if !reflect.DeepEqual(ids, []string{"add", "web", "api", "deploys", "notify", "name"}) {
		t.Errorf("ids %v", ids)
	}
	if page.Blocks[2].Button == nil || page.Blocks[2].Button.Style == nil || *page.Blocks[2].Button.Style != "prominent" {
		t.Errorf("the button's style: %+v", page.Blocks[2].Button)
	}
	kinds := 0
	for _, field := range reflect.VisibleFields(reflect.TypeOf(toolkit.UIBlock{})) {
		if field.Tag.Get("json") == "-" && field.Name != "Other" {
			kinds++
		}
	}
	if kinds != 16 {
		t.Errorf("%d kinds of block", kinds)
	}
}

func TestAStatusIsSentToAnAppThatHasIt(t *testing.T) {
	b := (&bench{}).helloWith(`["1","2"]`, `["ui.status","ui.later"]`).run("check", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).app(`{"jsonrpc":"2.0","id":2,"result":{}}`).goodbye()
	tool := b.tool()
	var shown []bool
	tool.Command("check", func(ctx context.Context, app *toolkit.App) error {
		first, err := app.UI.Status(toolkit.StatusBusy,
			toolkit.StatusOptions{Text: "Checks are running", Icon: "arrow.triangle.branch"})
		if err != nil {
			return err
		}
		second, err := app.UI.Status(toolkit.StatusNone)
		shown = []bool{first, second}
		return err
	})
	tool.Serve()
	if !reflect.DeepEqual(shown, []bool{true, true}) {
		t.Errorf("shown %v", shown)
	}
	same(t, b.lines(t)[1:],
		`{"jsonrpc":"2.0","id":1,"method":"ui/status","params":{"state":"busy","text":"Checks are running","icon":"arrow.triangle.branch"}}`,
		`{"jsonrpc":"2.0","id":2,"method":"ui/status","params":{"state":"none"}}`,
		`{"jsonrpc":"2.0","id":2,"result":{}}`)
}

func TestAStatusSendsItsWordsToAnAppThatDrawsThem(t *testing.T) {
	b := (&bench{}).helloWith(`["2"]`, `["ui.status","ui.status.activity"]`).run("check", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).goodbye()
	tool := b.tool()
	shown := false
	tool.Command("check", func(ctx context.Context, app *toolkit.App) error {
		var err error
		shown, err = app.UI.Status(toolkit.StatusBusy, toolkit.StatusOptions{
			Text: "Checks are running", Activity: "3", Since: time.Unix(1760450400, 500_000_000),
		})
		return err
	})
	tool.Serve()
	if !shown {
		t.Errorf("not shown")
	}
	// The words, and the start time in Unix seconds.
	same(t, b.lines(t)[1:],
		`{"jsonrpc":"2.0","id":1,"method":"ui/status","params":{"state":"busy","text":"Checks are running","activity":"3","since":1760450400.5}}`,
		`{"jsonrpc":"2.0","id":2,"result":{}}`)
}

func TestAStatusSendsNoWordsToAnAppFrom348(t *testing.T) {
	// 3.48 and 3.49 name ui.status and not its words: the status goes,
	// without them.
	b := (&bench{}).helloWith(`["2"]`, `["ui.status","ui.choice","preferences.options"]`).run("check", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).goodbye()
	tool := b.tool()
	shown := false
	tool.Command("check", func(ctx context.Context, app *toolkit.App) error {
		var err error
		shown, err = app.UI.Status(toolkit.StatusBusy, toolkit.StatusOptions{
			Text: "Checks are running", Activity: "3", Since: time.Now(),
		})
		return err
	})
	tool.Serve()
	if !shown {
		t.Errorf("the mark is shown")
	}
	same(t, b.lines(t)[1:],
		`{"jsonrpc":"2.0","id":1,"method":"ui/status","params":{"state":"busy","text":"Checks are running"}}`,
		`{"jsonrpc":"2.0","id":2,"result":{}}`)
}

func TestAStatusWithWordsWritesNothingForAnAppWithoutAStatus(t *testing.T) {
	b := (&bench{}).helloOffering(`["1","2"]`).run("check", 2).goodbye()
	tool := b.tool()
	shown := true
	tool.Command("check", func(ctx context.Context, app *toolkit.App) error {
		shown, _ = app.UI.Status(toolkit.StatusBusy, toolkit.StatusOptions{Activity: "3", Since: time.Now()})
		return nil
	})
	tool.Serve()
	if shown || len(b.lines(t)) != 2 {
		t.Errorf("shown %v, written %v", shown, b.lines(t))
	}
}

func TestAStatusWritesNothingForAnOlderApp(t *testing.T) {
	// An app before 3.48: its hello has no features. No answer is scripted,
	// so a request sent here would end with the link.
	b := (&bench{}).helloOffering(`["1","2"]`).run("check", 2).goodbye()
	tool := b.tool()
	shown := true
	var failed error
	tool.Command("check", func(ctx context.Context, app *toolkit.App) error {
		shown, failed = app.UI.Status(toolkit.StatusFailure, toolkit.StatusOptions{Text: "main is red"})
		return nil
	})
	tool.Serve()
	if shown || failed != nil {
		t.Errorf("the call says the status is not shown, and that is no error: %v, %v", shown, failed)
	}
	// Nothing was sent for it: only the two answers are on the link.
	same(t, b.lines(t),
		`{"jsonrpc":"2.0","id":"hello","result":{"protocolVersion":"2","toolVersion":"9.9.9"}}`,
		`{"jsonrpc":"2.0","id":2,"result":{}}`)

	// The same for an app that says what it has, and does not have this.
	other := (&bench{}).helloWith(`["2"]`, `["ui.choice"]`).run("check", 2).goodbye()
	second := other.tool()
	again := true
	second.Command("check", func(ctx context.Context, app *toolkit.App) error {
		again, _ = app.UI.Status(toolkit.StatusOK)
		return nil
	})
	second.Serve()
	if again || len(other.lines(t)) != 2 {
		t.Errorf("shown %v, written %v", again, other.lines(t))
	}
}

func TestSupportsIsTrueOnlyForWhatTheHelloListed(t *testing.T) {
	b := (&bench{}).helloWith(`["1"]`, `["ui.choice","preferences.options","ui.later"]`).run("ask", 2).goodbye()
	tool := b.tool()
	var has []bool
	tool.Command("ask", func(ctx context.Context, app *toolkit.App) error {
		for _, name := range []string{
			toolkit.FeatureChoice, toolkit.FeaturePreferenceOptions, toolkit.FeatureStatus,
			"ui.later", "ui.never",
		} {
			has = append(has, app.Supports(name))
		}
		return nil
	})
	tool.Serve()
	if !reflect.DeepEqual(has, []bool{true, true, false, true, false}) {
		t.Errorf("has %v", has)
	}
	names := []string{
		toolkit.FeatureStatus, toolkit.FeatureChoice, toolkit.FeaturePreferenceOptions,
		toolkit.FeatureStatusActivity, toolkit.FeatureOpenSettings, toolkit.FeatureChips,
		toolkit.FeatureSections, toolkit.FeatureNotice, toolkit.FeatureSlot, toolkit.FeatureFolderPicker,
		toolkit.FeatureActions, toolkit.FeatureMessages, toolkit.FeatureRichRows, toolkit.FeatureComposer,
		toolkit.FeaturePinnedBars, toolkit.FeatureMessageMarkdown, toolkit.FeatureImagePreview,
		toolkit.FeatureNoticeTap,
	}
	if !reflect.DeepEqual(names, []string{
		"ui.status", "ui.choice", "preferences.options", "ui.status.activity",
		"ui.open.settings", "ui.chips", "ui.sections", "notify.notice", "ui.slot", "preferences.folder",
		"ui.actions", "ui.messages", "ui.richRows", "ui.composer",
		"ui.pinnedBars", "ui.messageMarkdown", "ui.imagePreview", "notify.notice.tap",
	}) {
		t.Errorf("names %v", names)
	}

	// An app that says nothing has none of them.
	old := (&bench{}).hello().run("ask", 2).goodbye()
	before := old.tool()
	var none []bool
	before.Command("ask", func(ctx context.Context, app *toolkit.App) error {
		for _, name := range names {
			none = append(none, app.Supports(name))
		}
		return nil
	})
	before.Serve()
	if !reflect.DeepEqual(none, make([]bool, len(names))) {
		t.Errorf("none %v", none)
	}
}

func TestAChoiceIsBuiltAsTheProtocolsExample(t *testing.T) {
	options := []toolkit.UIChoiceOption{
		{Value: "green", Title: "Green"},
		{Value: "breathe green", Title: toolkit.LocalizedText{"en": "Pulsing green", "de": "Pulsierendes Grün"}},
	}
	data, err := os.ReadFile(filepath.Join("..", "..", "protocol", "examples", "messages.json"))
	if err != nil {
		t.Fatal(err)
	}
	var file struct {
		Examples []struct {
			About   string
			Message map[string]any
		}
	}
	if err := json.Unmarshal(data, &file); err != nil {
		t.Fatal(err)
	}
	var example any
	for _, each := range file.Examples {
		if each.About == "a page with a choice among fixed options" {
			tree := each.Message["params"].(map[string]any)["tree"].(map[string]any)
			example = tree["blocks"].([]any)[0]
		}
	}
	plain := func(block toolkit.UIBlock) any {
		written, err := json.Marshal(block)
		if err != nil {
			t.Fatal(err)
		}
		var value any
		if err := json.Unmarshal(written, &value); err != nil {
			t.Fatal(err)
		}
		return value
	}
	enabled := ui.Choice("light", "green", options,
		ui.ChoiceOptions{Title: "Mouse when green", Fallback: "Mouse when green: Green"})
	yes := true
	enabled.Choice.Enabled = &yes
	if built := plain(enabled); example == nil || !reflect.DeepEqual(built, example) {
		t.Errorf("built:\n%v\nthe example:\n%v", built, example)
	}

	// With no fallback given, the builder writes one: an app before 3.48
	// draws it in the menu's place.
	fallback := func(block toolkit.UIBlock) any { return plain(block).(map[string]any)["fallback"] }
	if got := fallback(ui.Choice("light", "green", options, ui.ChoiceOptions{Title: "Mouse when green"})); got != "Mouse when green: Green" {
		t.Errorf("the fallback: %v", got)
	}
	if got := fallback(ui.Choice("light", "green", options)); got != "Green" {
		t.Errorf("with no title, the selected option's title alone: %v", got)
	}
	both := fallback(ui.Choice("light", "breathe green", options, ui.ChoiceOptions{Title: "Mouse when green"}))
	if !reflect.DeepEqual(both, map[string]any{"en": "Mouse when green: Pulsing green", "de": "Mouse when green: Pulsierendes Grün"}) {
		t.Errorf("in every language either text has: %v", both)
	}
	if got := fallback(ui.Choice("light", "typed by hand", options, ui.ChoiceOptions{Title: "Light"})); got != "Light: typed by hand" {
		t.Errorf("a value that is no option's is written as it is: %v", got)
	}
	dimmed := ui.Choice("light", "green", options, ui.ChoiceOptions{Disabled: true})
	if dimmed.Choice.Enabled == nil || *dimmed.Choice.Enabled {
		t.Errorf("a disabled choice says so")
	}
	if dimmed.ID == nil || *dimmed.ID != "light" || dimmed.Type != "choice" {
		t.Errorf("its id and its kind: %+v", dimmed)
	}
	// A pick arrives as the event a field's change is, with the option's value.
	picked, ok := toolkit.PanelEvent{Block: "light", Kind: "change", Value: "breathe green"}.Text()
	if !ok || picked != "breathe green" {
		t.Errorf("picked %q", picked)
	}
}

// exampleBlocks is the blocks of the page the protocol's example about
// sends.
func exampleBlocks(t *testing.T, about string) []any {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("..", "..", "protocol", "examples", "messages.json"))
	if err != nil {
		t.Fatal(err)
	}
	var file struct {
		Examples []struct {
			About   string
			Message map[string]any
		}
	}
	if err := json.Unmarshal(data, &file); err != nil {
		t.Fatal(err)
	}
	for _, each := range file.Examples {
		if each.About == about {
			tree := each.Message["params"].(map[string]any)["tree"].(map[string]any)
			return tree["blocks"].([]any)
		}
	}
	t.Fatalf("no example %q", about)
	return nil
}

// plainJSON is blocks as JSON reads them back: maps, arrays and strings.
func plainJSON(t *testing.T, blocks ...toolkit.UIBlock) []any {
	t.Helper()
	written, err := json.Marshal(blocks)
	if err != nil {
		t.Fatal(err)
	}
	var value []any
	if err := json.Unmarshal(written, &value); err != nil {
		t.Fatal(err)
	}
	return value
}

func TestChipsAreBuiltAsTheProtocolsExample(t *testing.T) {
	yes, no := true, false
	options := []toolkit.UIChipOption{
		{Value: "whatsapp", Title: "WhatsApp", On: true},
		{Value: "signal", Title: toolkit.LocalizedText{"en": "Signal", "de": "Signal"}, Enabled: &yes},
		{Value: "slack", Title: "Slack", Enabled: &no, Reason: "Slack has its own switch"},
	}
	built := ui.Chips("networks", options, ui.ChipsOptions{
		Title: "Networks", Help: "Messages from a muted network are not announced.",
		Fallback: "Networks: WhatsApp",
	})
	built.Chips.Enabled = &yes
	if got, want := plainJSON(t, built), exampleBlocks(t, "a set of chips"); !reflect.DeepEqual(got, want) {
		t.Errorf("built:\n%v\nthe example:\n%v", got, want)
	}

	// With no fallback given, the builder writes one: an app without
	// ui.chips draws it in their place.
	fallback := func(block toolkit.UIBlock) any { return plainJSON(t, block)[0].(map[string]any)["fallback"] }
	if got := fallback(ui.Chips("networks", options, ui.ChipsOptions{Title: "Networks"})); got != "Networks: WhatsApp" {
		t.Errorf("the title, a colon and the titles of the options that are on: %v", got)
	}
	two := []toolkit.UIChipOption{options[0], {Value: "signal", Title: "Signal", On: true}}
	if got := fallback(ui.Chips("networks", two)); got != "WhatsApp, Signal" {
		t.Errorf("with no title, the titles alone: %v", got)
	}
	languages := []toolkit.UIChipOption{
		options[0],
		{Value: "sms", Title: toolkit.LocalizedText{"en": "Text messages", "de": "SMS"}, On: true},
		{Value: "signal", Title: "Signal"},
	}
	both := fallback(ui.Chips("networks", languages, ui.ChipsOptions{Title: "Networks"}))
	if !reflect.DeepEqual(both, map[string]any{"en": "Networks: WhatsApp, Text messages", "de": "Networks: WhatsApp, SMS"}) {
		t.Errorf("in every language any of the texts has: %v", both)
	}
	off := []toolkit.UIChipOption{{Value: "whatsapp", Title: "WhatsApp"}}
	if got := fallback(ui.Chips("networks", off, ui.ChipsOptions{Title: "Networks"})); got != "Networks: \u2014" {
		t.Errorf("a dash when none is on: %v", got)
	}
	if got := fallback(ui.Chips("networks", off)); got != "\u2014" {
		t.Errorf("a dash alone: %v", got)
	}
	dimmed := ui.Chips("networks", off, ui.ChipsOptions{Disabled: true})
	if dimmed.Chips.Enabled == nil || *dimmed.Chips.Enabled {
		t.Errorf("disabled chips say so")
	}
	if dimmed.ID == nil || *dimmed.ID != "networks" || dimmed.Type != "chips" {
		t.Errorf("their id and their kind: %+v", dimmed)
	}

	// Turning a chip is the event change, with the values of every option
	// then on, as JSON reads them: an array of anything.
	event := func(kind string, value any) toolkit.PanelEvent {
		return toolkit.PanelEvent{Block: "networks", Kind: kind, Value: value}
	}
	if got, ok := event("change", []any{"whatsapp"}).Values(); !ok || !reflect.DeepEqual(got, []string{"whatsapp"}) {
		t.Errorf("values %v %v", got, ok)
	}
	if got, ok := event("change", []any{}).Values(); !ok || got == nil || len(got) != 0 {
		t.Errorf("the last chip turned off: %v %v", got, ok)
	}
	if _, ok := event("change", []any{}).Text(); ok {
		t.Errorf("an array is no text")
	}
	if _, ok := event("change", "green").Values(); ok {
		t.Errorf("a choice's pick is no values")
	}
	if _, ok := event("tap", []any{"whatsapp"}).Values(); ok {
		t.Errorf("a tap is no values")
	}
	if _, ok := event("change", []any{1.0}).Values(); ok {
		t.Errorf("an array that is not all text")
	}
}

func TestSectionsAndHelpAreBuiltAsTheProtocolsExamples(t *testing.T) {
	sections := plainJSON(t, ui.Heading("Chats", ui.HeadingOptions{Section: true}), ui.Heading("Beeper"))
	if want := exampleBlocks(t, "a heading that starts a section")[0]; !reflect.DeepEqual(sections[0], want) {
		t.Errorf("a heading that starts a section: %v", sections[0])
	}
	if !reflect.DeepEqual(sections[1], map[string]any{"type": "heading", "text": "Beeper"}) {
		t.Errorf("a heading that does not: %v", sections[1])
	}
	toggle := plainJSON(t, ui.Toggle("pause", "Pause media", true,
		ui.ToggleOptions{Help: "Pauses what is playing while a message is spoken."}))
	if want := exampleBlocks(t, "a toggle with help"); !reflect.DeepEqual(toggle, want) {
		t.Errorf("a toggle with help:\n%v\n%v", toggle, want)
	}
	want := exampleBlocks(t, "a choice and a field with help")
	want[0].(map[string]any)["fallback"] = "Voice: Calm"
	got := plainJSON(
		t,
		ui.Choice("voice", "calm", []toolkit.UIChoiceOption{{Value: "calm", Title: "Calm"}},
			ui.ChoiceOptions{Title: "Voice", Help: "The voice messages are spoken in."}),
		ui.Field("token", ui.FieldOptions{
			Title: "Access token", Kind: ui.FieldSecret,
			Help: toolkit.LocalizedText{"en": "From Beeper's settings.", "de": "Aus Beepers Einstellungen."},
		}),
	)
	if !reflect.DeepEqual(got, want) {
		t.Errorf("a choice and a field with help:\n%v\n%v", got, want)
	}
	plain := plainJSON(t, ui.Heading("Counter"), ui.Toggle("notify", "Tell me", true), ui.Field("name"))
	if !reflect.DeepEqual(plain, []any{
		map[string]any{"type": "heading", "text": "Counter"},
		map[string]any{"type": "toggle", "id": "notify", "title": "Tell me", "value": true},
		map[string]any{"type": "field", "id": "name"},
	}) {
		t.Errorf("without them, nothing more is written: %v", plain)
	}
}

func TestANoticeIsSentToAnAppThatHasIt(t *testing.T) {
	b := (&bench{}).helloWith(`["2"]`, `["notify.notice"]`).run("tell", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).app(`{"jsonrpc":"2.0","id":2,"result":{}}`).goodbye()
	tool := b.tool()
	tool.Command("tell", func(ctx context.Context, app *toolkit.App) error {
		if err := app.Notify.ShowNotice("Claude finished", "the tests pass", "checkmark.circle", true); err != nil {
			return err
		}
		return app.Notify.ShowNotice("Waiting", "", "bell", false)
	})
	tool.Serve()
	same(t, b.lines(t)[1:3],
		`{"jsonrpc":"2.0","id":1,"method":"notify/notice","params":{"icon":"checkmark.circle","title":"Claude finished","detail":"the tests pass","system":true}}`,
		`{"jsonrpc":"2.0","id":2,"method":"notify/notice","params":{"icon":"bell","title":"Waiting"}}`)
}

func TestANoticeTapIsSentOnlyToAnAppThatHasIt(t *testing.T) {
	tap := &toolkit.NoticeTap{Panel: "remote", Block: "open:1"}
	b := (&bench{}).helloWith(`["2"]`, `["notify.notice","notify.notice.tap"]`).run("tell", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).goodbye()
	tool := b.tool()
	tool.Command("tell", func(ctx context.Context, app *toolkit.App) error {
		return app.Notify.ShowNoticeWithTap("Messages", "", "bell", true, tap)
	})
	tool.Serve()
	same(t, b.lines(t)[1:2],
		`{"jsonrpc":"2.0","id":1,"method":"notify/notice","params":{"icon":"bell","title":"Messages","system":true,"tap":{"panel":"remote","block":"open:1"}}}`)

	// An app with notices but not their tap: the notice goes, the tap does not.
	old := (&bench{}).helloWith(`["2"]`, `["notify.notice"]`).run("tell", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).goodbye()
	before := old.tool()
	before.Command("tell", func(ctx context.Context, app *toolkit.App) error {
		return app.Notify.ShowNoticeWithTap("Messages", "", "bell", true, tap)
	})
	before.Serve()
	same(t, old.lines(t)[1:2],
		`{"jsonrpc":"2.0","id":1,"method":"notify/notice","params":{"icon":"bell","title":"Messages","system":true}}`)
}

func TestANoticeIsAShortMessageForAnAppWithoutNotices(t *testing.T) {
	b := (&bench{}).helloWith(`["2"]`, `["ui.status"]`).run("tell", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).goodbye()
	tool := b.tool()
	tool.Command("tell", func(ctx context.Context, app *toolkit.App) error {
		return app.Notify.ShowNotice("Claude finished", "the tests pass", "checkmark.circle", true)
	})
	tool.Serve()
	same(t, b.lines(t)[1:2],
		`{"jsonrpc":"2.0","id":1,"method":"notify/hud","params":{"icon":"checkmark.circle","message":"Claude finished"}}`)
}

func TestDockIsSentOnlyToAnAppWithASlot(t *testing.T) {
	b := (&bench{}).helloWith(`["2"]`, `["ui.slot"]`).run("dock", 2).
		app(`{"jsonrpc":"2.0","id":1,"result":{}}`).goodbye()
	tool := b.tool()
	docked := false
	tool.Command("dock", func(ctx context.Context, app *toolkit.App) error {
		var err error
		docked, err = app.UI.DockToSlot()
		return err
	})
	tool.Serve()
	if !docked {
		t.Error("not docked")
	}
	if sent, _ := b.lines(t)[1].(map[string]any); sent["method"] != "ui/dock" {
		t.Errorf("sent %v", sent)
	}

	// An app before the slot: nothing is sent, and that is no error.
	old := (&bench{}).helloOffering(`["1","2"]`).run("dock", 2).goodbye()
	before := old.tool()
	again := true
	var failed error
	before.Command("dock", func(ctx context.Context, app *toolkit.App) error {
		again, failed = app.UI.DockToSlot()
		return nil
	})
	before.Serve()
	if again || failed != nil {
		t.Errorf("docked %v, %v", again, failed)
	}
	same(t, old.lines(t),
		`{"jsonrpc":"2.0","id":"hello","result":{"protocolVersion":"2","toolVersion":"9.9.9"}}`,
		`{"jsonrpc":"2.0","id":2,"result":{}}`)
}

func TestTheSlotsPlaceIsHandedToOnSlot(t *testing.T) {
	b := (&bench{}).helloWith(`["2"]`, `["ui.slot"]`).
		app(`{"jsonrpc":"2.0","method":"ui/slot","params":{"visible":true,"x":10,"y":20.5,"width":300,"height":200}}`).
		app(`{"jsonrpc":"2.0","method":"ui/slot","params":{"visible":false,"popOut":true}}`).goodbye()
	tool := b.tool()
	var seen []toolkit.UISlotParams
	tool.OnSlot = func(app *toolkit.App, slot toolkit.UISlotParams) { seen = append(seen, slot) }
	tool.Serve()
	if len(seen) != 2 {
		t.Fatalf("seen %v", seen)
	}
	if !seen[0].Visible || *seen[0].X != 10 || *seen[0].Y != 20.5 || *seen[0].Width != 300 || *seen[0].Height != 200 {
		t.Errorf("first %+v", seen[0])
	}
	if seen[1].Visible || seen[1].PopOut == nil || !*seen[1].PopOut {
		t.Errorf("second %+v", seen[1])
	}
}

func TestRichNativeBlocks(t *testing.T) {
	page := ui.TreeAtBottom(
		ui.Actions("bar", []toolkit.UIAction{ui.Action("back", "Back", ui.ActionOptions{Icon: "chevron.left"})}),
		ui.Row("Alice", ui.RowOptions{ID: "c1", Avatar: "a.png", Badge: "3", Emphasis: true}),
		ui.Message("Hi", ui.MessageOptions{Sender: "Alice", Timestamp: "3:20 PM"}),
		ui.Field("reply", ui.FieldOptions{SubmitIcon: "arrow.up.circle.fill", ClearOnSubmit: true}),
	)
	if page.ScrollToBottom == nil || !*page.ScrollToBottom || len(page.Blocks) != 4 {
		t.Fatalf("unexpected page %+v", page)
	}
	if page.Blocks[0].Fallback == nil || page.Blocks[2].Fallback == nil {
		t.Fatalf("expected fallbacks on actions and message")
	}
}

func TestPinnedBarsAndMessageMarkdown(t *testing.T) {
	page := ui.Pinned(
		ui.TreeAtBottom(
			ui.Message("**Hi**", ui.MessageOptions{Markdown: true}),
			ui.Message("plain"),
		),
		ui.Blocks(ui.Heading("Thread"), ui.If(false, ui.Heading("never"))),
		ui.Blocks(ui.Field("reply", ui.FieldOptions{SubmitTitle: "Send"})),
	)
	written, err := json.Marshal(page)
	if err != nil {
		t.Fatal(err)
	}
	var read map[string]any
	if err := json.Unmarshal(written, &read); err != nil {
		t.Fatal(err)
	}
	header, _ := read["header"].([]any)
	footer, _ := read["footer"].([]any)
	blocks, _ := read["blocks"].([]any)
	if len(header) != 1 || len(footer) != 1 || len(blocks) != 2 {
		t.Fatalf("written %s", written)
	}
	if blocks[0].(map[string]any)["markdown"] != true {
		t.Errorf("markdown not written: %s", written)
	}
	if _, ok := blocks[1].(map[string]any)["markdown"]; ok {
		t.Errorf("markdown written when not asked for: %s", written)
	}
	bare, err := json.Marshal(ui.Pinned(ui.Tree(ui.Text("x")), nil, ui.Blocks()))
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(bare), "header") || strings.Contains(string(bare), "footer") {
		t.Errorf("an empty header or footer is written: %s", bare)
	}
}

func TestMessageImagesAndAPreviewAnswer(t *testing.T) {
	page := ui.Tree(
		ui.Message("Look", ui.MessageOptions{ID: "msg-42", Image: "data:image/png;base64,iVBORw0KGgo=", ImageAlt: "A chart"}),
		ui.Message("plain"),
		ui.Image("chart.png", ui.ImageOptions{Alt: "Deploys", ID: "chart"}),
	)
	written, err := json.Marshal(page)
	if err != nil {
		t.Fatal(err)
	}
	var read map[string]any
	if err := json.Unmarshal(written, &read); err != nil {
		t.Fatal(err)
	}
	blocks, _ := read["blocks"].([]any)
	first, _ := blocks[0].(map[string]any)
	second, _ := blocks[1].(map[string]any)
	third, _ := blocks[2].(map[string]any)
	if first["id"] != "msg-42" || first["image"] != "data:image/png;base64,iVBORw0KGgo=" || first["imageAlt"] != "A chart" {
		t.Errorf("the picture is not written: %s", written)
	}
	for _, key := range []string{"id", "image", "imageAlt"} {
		if _, ok := second[key]; ok {
			t.Errorf("%s written when not asked for: %s", key, written)
		}
	}
	if third["id"] != "chart" {
		t.Errorf("the image block's id is not written: %s", written)
	}

	b := (&bench{}).helloOffering(`["1","2"]`).open("deploys", 2).tap("deploys", "msg-42", 3).goodbye()
	tool := b.tool()
	tool.Panel("deploys",
		func(app *toolkit.App, panel *toolkit.PanelHandle) (*toolkit.UITree, error) {
			return nil, nil
		},
		func(app *toolkit.App, panel *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			return toolkit.Preview(toolkit.UIImagePreview{Source: "chart.png", Title: "chart.png", Caption: "Alice"}), nil
		})
	tool.Serve()
	same(t, b.lines(t)[1:],
		`{"jsonrpc":"2.0","id":2,"result":{}}`,
		`{"jsonrpc":"2.0","id":3,"result":{"preview":{"source":"chart.png","title":"chart.png","caption":"Alice"}}}`)
}
