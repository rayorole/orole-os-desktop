package daemon

import (
	"bytes"
	"context"
	"encoding/json"
	"flag"
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"maps"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"testing"
	"time"
	"unicode/utf16"

	"github.com/rayorole/orole-os-desktop/internal/agents"
	"github.com/rayorole/orole-os-desktop/internal/automations"
	"github.com/rayorole/orole-os-desktop/internal/chat"
	"github.com/rayorole/orole-os-desktop/internal/chat/memory"
	"github.com/rayorole/orole-os-desktop/internal/chat/tools"
	"github.com/rayorole/orole-os-desktop/internal/daemon/api"
	"github.com/rayorole/orole-os-desktop/internal/database"
	"github.com/rayorole/orole-os-desktop/internal/ipc"
	"github.com/rayorole/orole-os-desktop/internal/llm"
	"github.com/rayorole/orole-os-desktop/internal/policy"
	"github.com/rayorole/orole-os-desktop/internal/projects"
	"github.com/rayorole/orole-os-desktop/internal/sandbox"
	"github.com/rayorole/orole-os-desktop/internal/search"
	"github.com/rayorole/orole-os-desktop/internal/skills"
	"github.com/rayorole/orole-os-desktop/migrations"
)

// Samples of the wire types for the Rust client (companion/crates/companion-protocol). Rewrite them with
//
//	go test ./internal/daemon -run TestProtocolFixtures -update
//
// Files: <package>.<Type>.json {full, zero}; chat.MsgPart, chat.ui and agents.Event with one entry per kind;
// settings.json {full, zero} of settings.list; params.json {method: {full, zero}}; events.json {topic: payload};
// endpoints.json.
const fixtureDir = "../../companion/fixtures"

var updateFixtures = flag.Bool("update", false, "rewrite companion/fixtures")

func TestProtocolFixtures(t *testing.T) {
	files := map[string]any{}
	for _, v := range fixtureTypes() {
		requireFull(t, v)
		files[reflect.TypeOf(v).String()+".json"] = fullAndZero(v)
	}
	files["settings.json"] = map[string]any{"full": fixtureSettings(), "zero": map[string]json.RawMessage{}}

	parts := fixtureParts()
	requireKinds(t, "../chat/api.go", "Part", slices.Collect(maps.Keys(parts)))
	requireFull(t, slices.Collect(maps.Values(parts)))
	files["chat.MsgPart.json"] = parts
	files["chat.ui.json"] = fixtureUISpecs(t)

	data := fixtureEventData()
	kinds := slices.Collect(maps.Keys(data))
	requireKinds(t, "../agents/chat_types.go", "Ev", kinds)
	requireKinds(t, "../agents/types.go", "Ev", append(kinds, agents.EvTitle, agents.EvOutputBytes)) // these two never reach a client
	files["agents.Event.json"] = fixtureAgentEvents(t, data)

	files["params.json"] = fixtureParams(t)
	events := fixtureEvents()
	for _, payload := range events {
		requireFull(t, payload)
	}
	files["events.json"] = events
	if runtime.GOOS == "windows" {
		files["endpoints.json"] = fixtureEndpoints(t)
	}
	if t.Failed() {
		return
	}

	for name, v := range files {
		got, err := json.MarshalIndent(v, "", "  ")
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		got = append(got, '\n')
		path := filepath.Join(fixtureDir, name)
		if *updateFixtures {
			if err := os.WriteFile(path, got, 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(path)
		if err != nil {
			t.Errorf("%v (run with -update)", err)
		} else if !bytes.Equal(got, bytes.ReplaceAll(want, []byte("\r\n"), []byte("\n"))) {
			t.Errorf("%s differs from what the daemon sends now; run with -update and adapt companion-protocol", name)
		}
	}
	onDisk, err := filepath.Glob(filepath.Join(fixtureDir, "*.json"))
	if err != nil {
		t.Fatal(err)
	}
	for _, path := range onDisk {
		name := filepath.Base(path)
		if _, ok := files[name]; !ok && name != "endpoints.json" {
			t.Errorf("%s belongs to no type any more; delete it", name)
		}
	}
}

func TestProtocolFixturesFullCheck(t *testing.T) {
	type Base struct {
		C string `json:"c"`
	}
	type inner struct {
		A string `json:"a"`
		B *int   `json:"b,omitempty"`
	}
	type outer struct {
		Base
		Items  []inner          `json:"items"`
		Raw    json.RawMessage  `json:"raw"`
		At     time.Time        `json:"at"`
		ByKey  map[string]inner `json:"byKey"`
		Again  []outer          `json:"again"`
		Hidden string           `json:"-"`
	}
	ok := outer{Base: Base{C: "c"}, Items: []inner{{A: "a"}, {B: new(0)}}, Raw: json.RawMessage(`1`), At: fixtureTime,
		ByKey: map[string]inner{"k": {A: "a", B: new(0)}}, Again: []outer{{}}}
	if got := zeroFields(ok); len(got) != 0 {
		t.Errorf("a filled value is reported: %v", got)
	}
	bad := outer{Items: []inner{{A: "a"}}, Raw: json.RawMessage(`null`), ByKey: map[string]inner{"k": {B: new(0)}}}
	got := zeroFields(bad)
	slices.Sort(got)
	if want := []string{"Base", "again", "at", "byKey.a", "items.b", "raw"}; !slices.Equal(got, want) {
		t.Errorf("zero fields = %v, want %v", got, want)
	}
}

func fullAndZero(v any) map[string]any {
	return map[string]any{"full": v, "zero": reflect.Zero(reflect.TypeOf(v)).Interface()}
}

func requireFull(t *testing.T, v any) {
	t.Helper()
	if zero := zeroFields(v); len(zero) > 0 {
		t.Errorf("%T: the full fixture leaves %s empty", v, strings.Join(zero, ", "))
	}
}

// zeroFields lists the json fields that v leaves empty. In a list a field counts as filled when one element fills it.
func zeroFields(v any) []string { return emptyIn([]reflect.Value{reflect.ValueOf(v)}, "", nil) }

func emptyIn(samples []reflect.Value, path string, seen []reflect.Type) (out []string) {
	if len(samples) == 0 {
		return nil
	}
	typ := samples[0].Type()
	var next []reflect.Value
	switch {
	case typ == reflect.TypeFor[time.Time](), typ == reflect.TypeFor[json.RawMessage]():
		return nil
	case typ.Kind() == reflect.Pointer:
		for _, s := range samples {
			next = append(next, s.Elem())
		}
	case typ.Kind() == reflect.Slice:
		for _, s := range samples {
			for i := range s.Len() {
				next = append(next, s.Index(i))
			}
		}
	case typ.Kind() == reflect.Map && typ.Elem().Kind() != reflect.Interface:
		for _, s := range samples {
			for _, k := range s.MapKeys() {
				next = append(next, s.MapIndex(k))
			}
		}
	case typ.Kind() == reflect.Struct && !slices.Contains(seen, typ): // a type inside itself is checked once
		for i := range typ.NumField() {
			f := typ.Field(i)
			name, _, _ := strings.Cut(f.Tag.Get("json"), ",")
			if !f.IsExported() || name == "-" {
				continue
			}
			if name == "" {
				name = f.Name
			}
			if path != "" {
				name = path + "." + name
			}
			var filled []reflect.Value
			for _, s := range samples {
				if fv := s.Field(i); !isEmpty(fv) {
					filled = append(filled, fv)
				}
			}
			if len(filled) == 0 {
				out = append(out, name)
			}
			out = append(out, emptyIn(filled, name, append(slices.Clip(seen), typ))...)
		}
		return out
	}
	return emptyIn(next, path, seen)
}

func isEmpty(v reflect.Value) bool {
	if raw, ok := v.Interface().(json.RawMessage); ok {
		return len(raw) == 0 || string(raw) == "null"
	}
	switch v.Kind() {
	case reflect.Slice, reflect.Map:
		return v.Len() == 0
	}
	return v.IsZero()
}

// requireKinds fails when a string constant with the prefix in a source file has no fixture entry.
func requireKinds(t *testing.T, file, prefix string, have []string) {
	t.Helper()
	f, err := parser.ParseFile(token.NewFileSet(), file, nil, 0)
	if err != nil {
		t.Fatal(err)
	}
	found := 0
	ast.Inspect(f, func(n ast.Node) bool {
		spec, ok := n.(*ast.ValueSpec)
		if !ok || !strings.HasPrefix(spec.Names[0].Name, prefix) || len(spec.Values) != 1 {
			return true
		}
		if lit, ok := spec.Values[0].(*ast.BasicLit); ok && lit.Kind == token.STRING {
			found++
			if kind, _ := strconv.Unquote(lit.Value); !slices.Contains(have, kind) {
				t.Errorf("no fixture for %s (%q)", spec.Names[0].Name, kind)
			}
		}
		return true
	})
	if found == 0 {
		t.Errorf("no %s* constants in %s", prefix, file)
	}
}

const (
	fixtureSec int64 = 1767225600 // 2026-01-01T00:00:00Z
	fixtureMs        = fixtureSec*1000 + 123
)

var fixtureTime = time.UnixMilli(fixtureMs).UTC()

// fixtureTypes are fully filled values, one per type that a client decodes.
func fixtureTypes() []any {
	attachment := chat.Attachment{ID: "att-1", Name: "notes.pdf", MIME: "application/pdf", Size: 2048}
	return []any{
		ipc.HelloParams{MinVersion: 1, Version: 1, Token: "example-token", Client: "companion"},
		ipc.HelloResult{Version: 1, DaemonVersion: "1.2.3", PID: 4321},
		api.Health{Version: "1.2.3", PID: 4321, StartedAt: fixtureTime, UptimeSec: 3600, DBVersion: 120, Platform: "windows/amd64",
			GoVersion: "go1.27.0", Goroutines: 42, MemAllocMB: 12.5, Terminals: 2, ProtocolVer: 1},
		fixtureAgentSettings(),

		fixtureBot(),
		fixtureBotInput(),
		chat.BotExport{Version: 1, Bot: fixtureBotInput()},
		fixtureMessage(),
		chat.MessagePage{Messages: []chat.Message{fixtureMessage()}, HasMore: true},
		chat.MessageWindow{Messages: []chat.Message{fixtureMessage()}, HasMore: true, HasNewer: true},
		chat.MessageHit{BotID: "bot-1", MessageID: "msg-1", Seq: 7, Role: "assistant", Author: "bot:bot-2", At: fixtureMs, Snippet: "…the plan for Monday…"},
		fixtureMessageDelta(),
		fixtureRunState(),
		fixtureBotChange(),
		fixtureMemoryChange(),
		attachment,
		chat.AttachmentUpload{ID: "att-1"},
		chat.AttachmentData{Attachment: attachment, DataBase64: "aGVsbG8="},
		chat.MemoryScope{ID: "shared:family", Name: "Family", Kind: "shared", Count: 3, Used: 250, Limit: 2200,
			Access: &chat.ScopeAccess{Scope: "shared:family", Read: true, Write: true}},
		chat.MemoryEntry{ID: "mem-1", Scope: "bot:bot-1", Kind: chat.KindFact, Text: "Prefers short answers.", Trust: chat.TrustUser,
			Author: "user", SourceMsgID: "msg-1", Pending: true, CreatedAt: fixtureMs, UpdatedAt: fixtureMs + 1000, InvalidatedAt: fixtureMs + 2000},
		chat.KnowledgeFile{Attachment: attachment, BotID: "bot-1", Status: "error", Error: "The file has no text.", Chunks: 12},
		chat.SkillProposal{ID: "proposal-1", BotID: "bot-1", Name: "weekly-report", Description: "Writes the weekly report.",
			Body: "# Weekly report\n\nList what changed.", Status: "pending", CreatedAt: fixtureMs},
		chat.AutomationSignal{BotID: "bot-1", Key: "signal-1", Label: "web_search: weather", Count: 5, Days: 3, Ready: true, Answered: true,
			FirstAt: fixtureMs, LastAt: fixtureMs + 1000},
		chat.ToolInfo{ID: chat.ToolWebSearch, Name: "Web search", Description: "Searches the web.", Available: true,
			Reason: "This model cannot run hosted web search.", Egress: "Search queries are sent to OpenRouter."},

		fixtureSession(),
		fixtureSessionDelta(),
		agents.LaunchOptions{
			Machine: "local",
			Harnesses: []agents.HarnessOption{{ID: "claude", Name: "Claude Code", Available: true, Executable: `C:\Tools\claude.exe`, Version: "2.1.0",
				Reasoning: []string{"low", "high"}, CustomModel: true, Modes: []agents.Mode{agents.ModeStructured, agents.ModeTerminal},
				Structured: true, Interactive: true, UnavailableReason: "Not signed in.",
				Models:          []agents.ModelOption{{ID: "opus", Name: "Opus", Reasoning: []string{"low", "high"}, Default: true}},
				PermissionModes: []agents.PermissionModeSupport{{Mode: "auto", Available: true, Approximated: true, Detail: "Runs in a sandbox."}}}},
			Projects:          []agents.ProjectOption{{ID: "project-1", Name: "atlas", Path: `C:\Projects\atlas`, Machine: "local", Git: true}},
			Directories:       []agents.DirectoryOption{{Path: `C:\Projects\atlas`, Name: "atlas", Git: true}},
			Worktree:          true,
			UnavailableReason: "The machine is offline.",
		},

		projects.Project{ID: "project-1", Name: "atlas", MachineID: "local", Path: `C:\Projects\atlas`, RemoteURL: "https://github.com/example/atlas.git",
			LastOpened: fixtureSec + 60, CreatedAt: fixtureSec, WorktreeRoot: `C:\Projects\worktrees`, WorktreeRootCustom: true, Missing: true, IsGit: true},
		projects.Worktree{ID: "worktree-1", ProjectID: "project-1", Name: "fix-login", Path: `C:\Projects\worktrees\fix-login`, Branch: "orole/fix-login",
			Head: "0123456789abcdef0123456789abcdef01234567", BaseRef: "main", IsMain: true, Detached: true, Locked: true, Prunable: true,
			CreatedAt: fixtureSec, Upstream: "origin/main", Ahead: 1, Behind: 2, Staged: 3, Unstaged: 4, Untracked: 5, Dirty: 12, StatusKnown: true,
			Error: "git status failed"},
		fixturePending(),
		llm.ProviderStatus{ID: "openrouter", Name: "OpenRouter", Kind: "builtin", Connected: true, KeyHint: "ab12", Valid: new(true),
			Error: "The key was rejected.", Account: &llm.Account{Label: "Personal", Remaining: new(4.25), Limit: new(10.5)}},
		llm.Model{ID: "anthropic/claude-opus", Name: "Claude Opus", Caps: llm.Caps{Tools: true, Vision: true, PDF: true, Reasoning: true,
			HostedTools: []string{"web_search"}, DeepResearch: true, ContextWindow: 200000}, Reasoning: []string{"low", "high"}},
		fixtureDefaults(),
		search.Response{Results: []search.Result{{Provider: "files:local", ID: `C:\Projects\atlas\main.go`, Title: "main.go", Subtitle: `C:\Projects\atlas`,
			Kind: "file", Score: 90.5, Action: map[string]string{"view": "files", "provider": "local", "path": `C:\Projects\atlas\main.go`, "isDir": "false"}}},
			Errors: map[string]string{"files:git": "context deadline exceeded"}},
		automations.Approval{RunID: "run-1", StepID: "ask", Name: "Release", Message: "Publish the release?", ExpiresAt: fixtureMs + 3600000},
		fixtureHandoff(),
	}
}

func fixtureAgentSettings() agentSettings {
	return agentSettings{YoloDisabled: true, AITitlesDisabled: true, DefaultPermissionMode: "auto", BotYolo: true, BotAutoApprove: true,
		BotToolAccess: chat.ToolAccessRead, BotTasks: fixtureBotTasks()}
}

func fixtureBotTasks() chat.BotTaskDefaults {
	return chat.BotTaskDefaults{Harness: "claude", Model: "opus", Reasoning: chat.TaskChoiceAuto, PermissionMode: "auto"}
}

func fixtureDefaults() llm.Defaults {
	return llm.Defaults{ChatModel: "openrouter/anthropic/claude-opus", MemoryModel: "openai/gpt-5-mini"}
}

// fixtureSettings is a settings.list reply: every value is free JSON.
func fixtureSettings() map[string]json.RawMessage {
	return map[string]json.RawMessage{
		"agents":          mustJSON(fixtureAgentSettings()),
		"llm.chatModel":   mustJSON(fixtureDefaults().ChatModel),
		"llm.memoryModel": mustJSON(fixtureDefaults().MemoryModel),
		"accessibility":   json.RawMessage(`{"reduceMotion":"system"}`),
		"sound":           json.RawMessage(`{"uiEnabled":true,"volume":0.35}`),
		"example.null":    json.RawMessage(`null`),
		"example.list":    json.RawMessage(`[1,"two",false]`),
	}
}

func fixtureBotConfig() chat.BotConfig {
	return chat.BotConfig{
		Tools:      []chat.BotTool{{ID: chat.ToolWebSearch, Params: map[string]any{"maxResults": 5}}, {ID: chat.ToolDatetime}},
		MCPServers: []string{"mcp-1"}, Skills: []string{"weekly-report"},
		Executive: true, CodeTasks: true, Computer: true, ToolAccess: chat.ToolAccessWrite, Tasks: fixtureBotTasks(),
		Jarvis: chat.BotJarvis{Enabled: true, Policy: "Only when the build is broken.", VoiceID: "voice-1", TTSModel: "tts-1"},
		Memory: []chat.ScopeAccess{{Scope: chat.ScopeUser, Read: true, Write: true}},
		Limits: chat.BotLimits{MaxSteps: 12, MaxToolCalls: 40}, Setup: true, Pinned: true,
	}
}

func fixtureBotInput() chat.BotInput {
	return chat.BotInput{ID: "bot-1", Name: "Ada", Avatar: "🦉", Color: "blue", Description: "Plans the week", Instructions: "Be brief.",
		Provider: "openrouter", Model: "anthropic/claude-opus", Reasoning: "high", Config: fixtureBotConfig()}
}

func fixtureBot() chat.Bot {
	in := fixtureBotInput()
	return chat.Bot{ID: in.ID, Name: in.Name, Avatar: in.Avatar, Color: in.Color, Description: in.Description, Instructions: in.Instructions,
		Provider: in.Provider, Model: in.Model, Reasoning: in.Reasoning, Config: in.Config, CreatedAt: fixtureMs, UpdatedAt: fixtureMs + 1000,
		Running: true, Paused: true, LastMessage: &chat.MessagePreview{Role: "assistant", Text: "Which day suits you?", At: fixtureMs + 2000, Awaiting: true}}
}

// fixtureParts has one part per type; hiddenText is a text part that a client must not show.
func fixtureParts() map[string]chat.MsgPart {
	return map[string]chat.MsgPart{
		chat.PartText:       {Type: chat.PartText, Text: "Hé **Ada** 👋"},
		"hiddenText":        {Type: chat.PartText, Text: "Introduce yourself.", Hidden: true},
		chat.PartReasoning:  {Type: chat.PartReasoning, Text: "The user wants a plan."},
		chat.PartTool:       {Type: chat.PartTool, ID: "call-1", Name: chat.ToolWebSearch, Status: "done", Summary: "5 results", DurationMs: 1200},
		chat.PartCitation:   {Type: chat.PartCitation, URL: "https://example.com/a", Title: "Example", Snippet: "An example page."},
		chat.PartAttachment: {Type: chat.PartAttachment, AttachmentID: "att-1", Name: "notes.pdf", MIME: "application/pdf", Size: 2048},
		chat.PartReport:     {Type: chat.PartReport, Title: "Heat pumps", Text: "# Heat pumps\n\nThey move heat."},
		chat.PartDelegation: {Type: chat.PartDelegation, ID: "delegation-1", Name: "Grace", BotID: "bot-2", Status: "done", Summary: "Handed off", Text: "Check the numbers."},
		chat.PartMemory:     {Type: chat.PartMemory, Text: "Memory updated"},
		chat.PartNotice:     {Type: chat.PartNotice, Text: "Summarised 40 earlier messages."},
		chat.PartQuestion: {Type: chat.PartQuestion, Text: "Which day suits you?",
			Choices: []chat.Choice{{Label: "Monday", Description: "In the morning"}, {Label: "Tuesday"}}},
		chat.PartUI:   {Type: chat.PartUI, ID: tools.ShowTodo, Name: "todo", Spec: `{"items":[{"id":"a","text":"Pack","status":"active"}]}`},
		chat.PartTask: {Type: chat.PartTask, ID: "task-1", Title: "Fix the login", Name: "claude"},
		chat.PartCall: {Type: chat.PartCall, ID: "phone-1", Name: "outbound", Status: "completed", Title: "The build failed", DurationMs: 65000, Summary: "$0.13"},
		chat.PartComputer: {Type: chat.PartComputer, ID: "computer", Name: "ask_user_to_take_over", Status: chat.ComputerWaiting, Title: "Using the computer",
			Text: "Waiting for you", Summary: "Opened the browser", BotID: "bot-1"},
	}
}

// fixtureMessage holds every part type.
func fixtureMessage() chat.Message {
	all := fixtureParts()
	var parts []chat.MsgPart
	for _, kind := range slices.Sorted(maps.Keys(all)) {
		parts = append(parts, all[kind])
	}
	return chat.Message{ID: "msg-1", BotID: "bot-1", Seq: 7, Role: "assistant", Author: "bot:bot-2", Parts: parts, Status: chat.StatusError,
		Usage: &chat.MessageUsage{InputTokens: new(int64(1200)), OutputTokens: new(int64(340)), CostUSD: new(0.0125)},
		Error: "The provider stopped answering.", Model: "openrouter/anthropic/claude-opus", CreatedAt: fixtureMs, FinishedAt: fixtureMs + 4000, CallID: "phone-1"}
}

// fixtureMessageDelta continues the visible text of fixtureMessage.
func fixtureMessageDelta() chat.MessageDelta {
	m := fixtureMessage()
	i := slices.IndexFunc(m.Parts, func(p chat.MsgPart) bool { return p.Type == chat.PartText && !p.Hidden })
	return chat.MessageDelta{BotID: m.BotID, MessageID: m.ID, Part: i, Type: chat.PartText, From: len(utf16.Encode([]rune(m.Parts[i].Text))), Text: " and more"}
}

func fixtureRunState() chat.RunState {
	return chat.RunState{BotID: "bot-1", Running: true, MessageID: "msg-1", Paused: true}
}

func fixtureBotChange() chat.BotChange { return chat.BotChange{ID: "bot-1", Action: "archived"} }

func fixtureMemoryChange() chat.MemoryChange { return chat.MemoryChange{Scope: "bot:bot-1"} }

// fixtureUISpecs runs the real tools, because the Go types of the specs are private to them.
func fixtureUISpecs(t *testing.T) map[string]json.RawMessage {
	ctx := t.Context()
	out := map[string]json.RawMessage{}
	add := func(tool string, res chat.ToolResult, err error) {
		t.Helper()
		if err != nil || res.IsError || len(res.Parts) != 1 {
			t.Fatalf("%s: %v %s", tool, err, res.Text)
		}
		out[res.Parts[0].Name] = json.RawMessage(res.Parts[0].Spec)
	}

	args := map[string]string{
		tools.ShowTable: `{"caption":"Trips","columns":[{"key":"city","label":"City","priority":"primary"},
			{"key":"cost","label":"Cost","priority":"secondary","format":{"kind":"currency","decimals":2,"compact":true,"unit":"pp","currency":"EUR",
			"basis":"unit","style":"date","max":3,"trueLabel":"Yes","falseLabel":"No"}}],
			"rows":[{"city":"Gent","cost":12.5},{"city":["Brugge","Ieper"],"cost":null}]}`,
		tools.ShowChart: `{"label":"Visitors","value":"1,204","delta":"+12%","trend":"up","upIsGood":true,"points":[1,2.5,4],"variant":"line"}`,
		tools.ShowDiagram: `{"title":"Parts","nodes":[{"id":"a","label":"App","x":10,"y":10,"width":130,"height":50,"shape":"round"},
			{"id":"b","label":"Service","x":300,"y":10}],"links":[{"from":"a","to":"b","label":"pipe"}]}`,
		tools.ShowFlow: `{"nodes":[{"id":"a","label":"Build","column":0,"row":0,"state":"done"},{"id":"b","label":"Test","column":1,"row":1,"state":"active"}],
			"edges":[{"from":"a","to":"b"}]}`,
		tools.ShowMath:      `{"label":"Area","steps":[{"expression":"3 × 4 = 12","note":"width times height"}]}`,
		tools.ShowSpecSheet: `{"title":"Laptop","subtitle":"14 inch","rows":[{"label":"Memory","value":"32 GB","emphasis":true}]}`,
		tools.ShowComparison: `{"traitLabels":["Price","Range"],"options":[{"id":"a","name":"Bike","headline":"Cheap","traits":["€ 500",null]},
			{"id":"b","name":"Car","headline":"Far","traits":["€ 20,000","600 km"]}],"recommendedId":"a","reason":"It is a short trip."}`,
		tools.ShowTimeline: `{"title":"Launch","events":[{"id":"e1","when":"past","time":"Mar 4","title":"Design done","detail":"Specs locked"}]}`,
		tools.ShowJob: `{"title":"Import","stages":[{"name":"Read","weight":1,"description":"Reads the file"},{"name":"Write","weight":2}],
			"stageIndex":1,"stageProgress":0.5,"eta":"2 min","elapsedMs":4000,"outcome":{"status":"partial","summary":"3 rows skipped"}}`,
		tools.ShowTodo: `{"title":"Trip","description":"Before Friday","maxVisible":1,
			"items":[{"id":"a","text":"Book","description":"A hotel","status":"failed","reason":"Full"}]}`,
		tools.ShowDocument: `{"title":"Plan","content":"# Plan\n\n- One","version":2}`,
	}
	for _, spec := range (tools.Show{}).Specs(chat.Bot{}, llm.Caps{Tools: true}) {
		res, err := tools.Show{}.Call(ctx, chat.RunContext{}, spec.Name, json.RawMessage(args[spec.Name]))
		add(spec.Name, res, err)
		var schema map[string]any
		if err := json.Unmarshal(spec.Schema, &schema); err != nil {
			t.Fatal(err)
		}
		var value any
		if err := json.Unmarshal([]byte(res.Parts[0].Spec), &value); err != nil {
			t.Fatal(err)
		}
		if missing := missingProperties(schema, []any{value}, spec.Name); len(missing) > 0 {
			t.Errorf("the ui fixture leaves out %s", strings.Join(missing, ", "))
		}
	}

	draft := tools.Automations{Runtime: automationDraft{}}
	res, err := draft.Call(ctx, chat.RunContext{BotID: "bot-1", Author: "user"}, "propose_automation",
		json.RawMessage(`{"definition":{"name":"Morning news"},"rationale":"You ask for it every day."}`))
	add("propose_automation", res, err)

	res, err = skillCard(t)
	add("propose_skill", res, err)
	return out
}

// missingProperties lists the properties of a JSON schema that no sample has.
func missingProperties(schema map[string]any, samples []any, path string) (out []string) {
	if items, ok := schema["items"].(map[string]any); ok {
		var elems []any
		for _, s := range samples {
			elems = append(elems, s.([]any)...)
		}
		return missingProperties(items, elems, path)
	}
	properties, _ := schema["properties"].(map[string]any)
	for name, sub := range properties {
		var have []any
		for _, s := range samples {
			if v, ok := s.(map[string]any)[name]; ok {
				have = append(have, v)
			}
		}
		if len(have) == 0 {
			out = append(out, path+"."+name)
			continue
		}
		out = append(out, missingProperties(sub.(map[string]any), have, path+"."+name)...)
	}
	return out
}

// automationDraft accepts every draft under a fixed id.
type automationDraft struct{ tools.AutomationRuntime }

func (automationDraft) Propose(_ context.Context, botID string, d automations.Definition, rationale, _ string) (automations.ProposeResult, error) {
	return automations.ProposeResult{Proposal: automations.Proposal{ID: "proposal-1", BotID: botID, Definition: d, Rationale: rationale}}, nil
}

// skillCard offers an update to a skill the bot made before, so that every field of the card is set.
func skillCard(t *testing.T) (chat.ToolResult, error) {
	ctx, dir := t.Context(), t.TempDir()
	db, err := database.Open(filepath.Join(dir, "x.db"), migrations.FS)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	registry, err := skills.NewStore(filepath.Join(dir, "skills"))
	if err != nil {
		t.Fatal(err)
	}
	store, err := memory.New(memory.Config{DB: db.DB, DataDir: dir, Skills: registry})
	if err != nil {
		t.Fatal(err)
	}
	defer store.Close()
	if _, err := db.Exec(`INSERT INTO bots(id, name, description, config, created_at, updated_at) VALUES ('bot-1','Ada','','{}',1,1)`); err != nil {
		t.Fatal(err)
	}
	p, _, err := store.Propose(ctx, chat.Bot{ID: "bot-1"}, "weekly-report", "Writes the weekly report.", "First version.")
	if err != nil {
		t.Fatal(err)
	}
	if err := store.ResolveSkill(ctx, p.ID, true); err != nil {
		t.Fatal(err)
	}
	list := store.Tools()
	tool := list[slices.IndexFunc(list, func(c chat.Tool) bool { return c.ID() == "propose_skill" })]
	res, err := tool.Call(ctx, chat.RunContext{BotID: "bot-1"}, "propose_skill",
		json.RawMessage(`{"name":"weekly-report","description":"Writes the weekly report.","body":"List what changed."}`))
	if err != nil || len(res.Parts) != 1 {
		return res, err
	}
	var card map[string]any
	if err := json.Unmarshal([]byte(res.Parts[0].Spec), &card); err != nil {
		return res, err
	}
	if card["updates"] != true {
		t.Errorf("the skill card is not an update: %v", card)
	}
	res.Parts[0].Spec = strings.Replace(res.Parts[0].Spec, card["proposalId"].(string), "proposal-1", 1)
	return res, nil
}

func fixtureUsage() *agents.ContextUsage {
	return &agents.ContextUsage{Source: "claude", InputTokens: new(int64(900)), OutputTokens: new(int64(300)), CachedTokens: new(int64(15000)),
		ContextTokens: new(int64(16200)), ContextWindow: new(int64(200000)), At: fixtureTime,
		Breakdown: &agents.ContextBreakdown{Model: "opus", UsedTokens: 16200, WindowTokens: 200000, AutoCompactTokens: new(int64(160000)), At: fixtureTime,
			Categories: []agents.ContextCategory{{Name: "Memory files", Tokens: 1200, Kind: "used",
				Items: []agents.ContextItem{{Name: "AGENTS.md", Detail: "Project", Tokens: 1200}}}}}}
}

func fixtureBilled() *agents.TokenTotals {
	return &agents.TokenTotals{Input: 900, Output: 300, CacheRead: 15000, CacheWrite: 600, Reasoning: 100, Total: 16800, Work: 1800, CostUSD: 0.42,
		Unpriced: []string{"claude/opus"}}
}

func fixturePermission() agents.PermissionRequest {
	return agents.PermissionRequest{ID: "perm-1", Tool: "Bash", Summary: "bun test", Input: json.RawMessage(`{"command":"bun test"}`),
		InputJSON: `{"command":"bun test"}`, At: fixtureTime}
}

func fixtureQuestion() agents.QuestionRequest {
	return agents.QuestionRequest{ID: "question-1", At: fixtureTime, ExpiresAt: new(fixtureTime.Add(5 * time.Minute)),
		Questions: []agents.Question{{ID: "q1", Header: "Database", Prompt: "Which database?", Multiple: true, AllowText: true, Secret: true,
			Options: []agents.QuestionOption{{ID: "sqlite", Label: "SQLite", Description: "One file"}}}}}
}

func fixtureSession() agents.Session {
	return agents.Session{
		ID: "task-1", Kind: "claude", Machine: "local", Project: `C:\Projects\atlas`, ProjectID: "project-1", Dir: `C:\Projects\worktrees\fix-login`,
		Branch: "orole/fix-login", BaseRef: "0123456789abcdef0123456789abcdef01234567", WorktreeOwned: true, Model: "opus", Reasoning: "high",
		Title: "Fix the login", Pinned: true, Task: "The login fails on Windows.", Mode: agents.ModeStructured, Command: "claude", PermissionMode: "manual",
		Pid: 4321, Status: agents.StatusNeedsYou, Live: true,
		Followup: agents.FollowupCapabilities{Attachments: true, Model: true, Reasoning: true, Reason: "Effort can change when the task has ended.",
			PermissionMode: true, PermissionModeRestarts: true, PermissionModeReason: "Wait until the task is idle."},
		Activity: "bun test", Tail: "18 passed", LastMessage: "The test passes now.", AgentSessionID: "cli-session-1", TerminalID: "terminal-1",
		TranscriptRef: `C:\Projects\transcript.jsonl`, ParentID: "task-0", PRURL: "https://github.com/example/atlas/pull/7", PRNumber: 7, Group: "group-1",
		Chain: []string{"automation-1"}, Owner: "bot:bot-1", CallID: "phone-1", Review: agents.ReviewSentBack, ReviewNote: "Add a test.",
		CheckState: agents.CheckFailing, CheckCommand: "bun test", CheckOutput: "1 failed", Files: 3, Additions: 40, Deletions: 12, Turns: 2, Prompts: 3,
		ToolCalls: 9, FailedTools: 1, Subagents: 2, Tokens: 1800, Billed: fixtureBilled(),
		Pending: []agents.PermissionRequest{fixturePermission()}, Usage: fixtureUsage(), Questions: []agents.QuestionRequest{fixtureQuestion()},
		Queue: []agents.QueuedPrompt{{ID: "queue-1", Text: "Then update the docs.", Model: "opus", Reasoning: "high", State: "paused",
			Error: "The service restarted.", CreatedAt: fixtureTime}},
		Result: "Done.", Error: "The process ended.", ExitCode: new(1), StartedAt: fixtureTime, EndedAt: new(fixtureTime.Add(time.Hour)),
		UpdatedAt: fixtureTime.Add(time.Hour),
	}
}

func fixtureSessionDelta() agents.SessionDelta {
	return agents.SessionDelta{ID: "task-1", UpdatedAt: fixtureTime.Add(time.Second), Activity: new("bun test"), Tail: new("18 passed"),
		LastMessage: new("The test passes now."), AgentSessionID: new("cli-session-1"), Model: new("opus"), TranscriptRef: new(`C:\Projects\transcript.jsonl`),
		Files: new(3), Additions: new(40), Deletions: new(0), ToolCalls: new(9), FailedTools: new(1), Tokens: new(int64(1800)),
		Billed: fixtureBilled(), Usage: fixtureUsage()}
}

type eventData struct {
	text string
	data any // nil is sent as null
}

// fixtureEventData has one entry per kind. The maps have no Go type: they copy what internal/agents sends.
func fixtureEventData() map[string]eventData {
	return map[string]eventData{
		agents.EvInit:    {"", map[string]string{"agentSessionId": "cli-session-1", "model": "opus"}},
		agents.EvPrompt:  {"The login fails on Windows.", nil},
		agents.EvMessage: {"The test passes now.", map[string]string{"id": "item-1", "phase": "final_answer"}},
		agents.EvTool: {"search cookies", agents.ToolData{ID: "call-1", Name: "search", Server: "docs", Status: "running",
			Input: json.RawMessage(`{"query":"cookies"}`)}},
		agents.EvToolResult:     {"2 pages", agents.ToolData{ID: "call-1", Name: "search", Server: "docs", Status: "ok", Output: "2 pages"}},
		agents.EvPermission:     {"Bash", fixturePermission()},
		agents.EvDecision:       {"Allowed Bash", map[string]any{"id": "perm-1", "allow": true, "reason": "Fine", "tool": "Bash"}},
		agents.EvTurnDone:       {"Done.", map[string]any{"ok": true, "result": "Done.", "subtype": "success"}},
		agents.EvNeedsInput:     {"Claude is waiting for your input", nil},
		agents.EvWorking:        {"Working", nil},
		agents.EvActivity:       {"Thinking: the cookie path", nil},
		agents.EvError:          {"The model is overloaded.", nil},
		agents.EvExit:           {"", map[string]any{"code": 1, "stopped": false, "stderr": "killed"}},
		agents.EvSystem:         {"Resumed after a restart.", nil},
		agents.EvTranscript:     {`C:\Projects\transcript.jsonl`, nil},
		agents.EvPermCancel:     {"", map[string]string{"id": "perm-1"}},
		agents.EvReasoning:      {"The cookie path is wrong.", map[string]string{"id": "item-1"}},
		agents.EvImage:          {"A red fox", agents.ImageData{ID: "image-1", Path: `C:\Projects\fox.png`, Mime: "image/png", Prompt: "A red fox"}},
		agents.EvUsage:          {"", *fixtureUsage()},
		agents.EvQuestion:       {"", fixtureQuestion()},
		agents.EvQuestionCancel: {"", map[string]string{"id": "question-1"}},
		agents.EvAnswer: {"", map[string]any{"id": "question-1", "cancelled": false,
			"answers": []agents.QuestionAnswer{{QuestionID: "q1", Values: []string{"sqlite"}}}}},
		agents.EvSources: {"", agents.SourcesData{ID: "item-1",
			Items: []agents.SourceReference{{ID: "s1", Title: "Docs", URL: "https://example.com/docs", Snippet: "Cookies"}}}},
		agents.EvFile:        {"", agents.FileData{ID: "item-1", Path: "src/login.ts", Name: "login.ts", Mime: "text/plain", Status: "modified", Summary: "Edited"}},
		agents.EvImageStatus: {"", agents.ImageStatusData{ID: "image-1", Status: "failed", Prompt: "A red fox", Error: "No credits left."}},
		agents.EvSubagent: {"", agents.SubagentData{ID: "agent-1", Name: "explorer", Status: "running", Task: "Find the cookie code", Message: "Reading",
			ToolCallID: "call-1"}},
		agents.EvGuardrail: {"", agents.GuardrailData{ID: "item-1", Kind: "refusal", Message: "The model declined.", Source: "claude"}},
	}
}

func fixtureAgentEvents(t *testing.T, data map[string]eventData) map[string]agents.Event {
	out := map[string]agents.Event{}
	var toolData []agents.ToolData
	for i, kind := range slices.Sorted(maps.Keys(data)) {
		d := data[kind]
		if tool, ok := d.data.(agents.ToolData); ok { // input is on the call, output on its result
			toolData = append(toolData, tool)
		} else if d.data != nil {
			requireFull(t, d.data)
		}
		out[kind] = agents.Event{ID: int64(i + 1), SessionID: "task-1", At: fixtureTime, Kind: kind, Text: d.text, Data: mustJSON(d.data)}
	}
	requireFull(t, toolData)
	requireFull(t, slices.Collect(maps.Values(out)))
	return out
}

func fixturePending() policy.Pending {
	return policy.Pending{ID: "approval-1", Actor: "bot:bot-1", Action: "mcp.tool.call", Resource: "mcp/mail/send", Detail: "Send a mail to Grace",
		Effect: policy.EffectWrite, FromHint: true, Reason: "Writes need your approval.", CreatedAt: fixtureMs, ExpiresAt: fixtureMs + 300000, CanRemember: true}
}

func fixtureHandoff() sandbox.HandoffState {
	return sandbox.HandoffState{BotID: "bot-1", Pending: true, Reason: "Please sign in.", Since: fixtureMs}
}

func fixtureAutomationRun() automations.Run {
	step := automations.Step{ID: "check", Name: "Check", Type: "condition", Params: json.RawMessage(`{"condition":"true"}`), When: "true", TimeoutSec: 300,
		Retries: 1, BackoffMs: 1000, OnError: "stop", Strategy: "at-most-once"}
	outer, ask := step, step
	ask.ID, ask.Name, ask.Type, ask.Params = "ask", "Ask", "approval", json.RawMessage(`{"message":"Publish the release?"}`)
	outer.Then, outer.Else = []automations.Step{ask}, []automations.Step{ask}
	outer.Else[0].ID = "ask-else"
	return automations.Run{ID: "run-1", AutomationID: "automation-1", Name: "Release", Status: "waiting-approval", TriggerType: "watch",
		TriggerData: json.RawMessage(`{"branch":"main"}`), Chain: []string{"automation-1"}, Error: "The step failed.",
		CreatedAt: fixtureMs, StartedAt: fixtureMs + 1000, FinishedAt: fixtureMs + 2000,
		Definition: automations.Definition{SchemaVersion: automations.SchemaVersion, ID: "automation-1", Name: "Release", Description: "Publishes a release",
			Enabled: true, Steps: []automations.Step{outer}, AllowedExecutables: []string{"git"}, AllowedHosts: []string{"example.com"}, AllowHTTP: true,
			Concurrency: 1, TimeoutSec: 3600,
			Trigger: automations.Trigger{Type: "watch", Schedule: "@daily", CatchUp: "skip", Event: "task.status", Filter: "true",
				Watch: &automations.Watch{Source: "github", Kind: "push", Repo: "example/atlas", Branch: "main", Server: "mcp-1", Tool: "list_deployments",
					Args: map[string]any{"limit": 5}, States: []string{"ready"}, IntervalSec: 60}}}}
}

// fixtureEvents are the topics that a client of phases 2, 3 and 5 listens to.
func fixtureEvents() map[string]any {
	callMessage, callDelta := fixtureMessage(), fixtureMessageDelta()
	callMessage.ID, callDelta.MessageID = "msg-2", "msg-2"
	return map[string]any{
		"chat.message":       fixtureMessage(),
		"chat.message.delta": fixtureMessageDelta(),
		"chat.run":           fixtureRunState(),
		"chat.bot":           chat.BotChange{ID: "bot-1", Action: "restored"},
		"chat.memory":        fixtureMemoryChange(),
		"chat.call.message":  callMessage,
		"chat.call.delta":    callDelta,
		"agents.updated":     fixtureSession(),
		"agents.delta":       fixtureSessionDelta(),
		"agents.event": agents.Event{ID: 12, SessionID: "task-1", At: fixtureTime, Kind: agents.EvReasoning, Text: "The cookie path is wrong.",
			Data: json.RawMessage(`{"id":"item-1"}`)},
		"agents.removed":    map[string]string{"id": "task-1"},
		"projects.changed":  map[string]string{"projectId": "project-1"},
		"worktrees.changed": map[string]string{"projectId": "project-1"},
		"policy.pending":    map[string]any{"items": []policy.Pending{fixturePending()}},
		"policy.resolved":   map[string]any{"id": "approval-1"},
		"settings.changed":  map[string]any{"key": "agents", "value": fixtureAgentSettings()},
		"llm.changed":       llm.Change{ID: "openrouter"},
		"automations.run":   fixtureAutomationRun(),
		"sandbox.handoff":   fixtureHandoff(),
	}
}

type idParam = struct {
	ID string `json:"id"`
}

// fixtureParams has the parameters of each method that a client of phases 2 and 3 calls.
func fixtureParams(t *testing.T) map[string]any {
	bot, task, project := chat.BotRef{ID: "bot-1"}, idParam{"task-1"}, idParam{"project-1"}
	params := map[string]any{
		"daemon.health":   none{},
		"daemon.shutdown": none{},
		"settings.list":   none{},
		"settings.set": struct {
			Key   string          `json:"key"`
			Value json.RawMessage `json:"value"`
		}{"sound", json.RawMessage(`{"uiEnabled":true,"volume":0.35}`)},
		"search.providers": none{},
		"search.query": struct {
			Query     string   `json:"query"`
			Providers []string `json:"providers"`
			Limit     int      `json:"limit"`
		}{"main", []string{"files:local"}, 20},

		"chat.bots.list":       none{},
		"chat.bots.get":        bot,
		"chat.bots.save":       fixtureBotInput(),
		"chat.bots.archive":    bot,
		"chat.bots.archived":   none{},
		"chat.bots.restore":    bot,
		"chat.bots.export":     bot,
		"chat.bots.import":     chat.BotExport{Version: 1, Bot: fixtureBotInput()},
		"chat.bots.pin":        chat.PinRequest{ID: "bot-1", Pinned: true},
		"chat.messages.list":   chat.MessagesRequest{BotID: "bot-1", BeforeSeq: 7, Limit: 50},
		"chat.messages.search": chat.MessageSearchRequest{Query: "plan monday", BotID: "bot-1", Limit: 20},
		"chat.messages.around": chat.MessagesAroundRequest{BotID: "bot-1", MessageID: "msg-1", Limit: 50},
		"chat.send": chat.SendRequest{BotID: "bot-1", Text: "Plan my week", AttachmentIDs: []string{"att-1"}, Mode: chat.ModeResearch,
			Mentions: []string{"bot-2"}, Skills: []string{"weekly-report"}, Integrations: []string{"mcp-1"}, ClientNonce: "nonce-1"},
		"chat.cancel":       bot,
		"chat.queue.pause":  bot,
		"chat.queue.resume": bot,
		"chat.queue.cancel": chat.QueueItemRef{BotID: "bot-1", MessageID: "msg-1"},
		"chat.regenerate":   chat.RegenerateRequest{BotID: "bot-1", MessageID: "msg-1"},
		"chat.clear":        bot,
		"chat.draft.send":   chat.DraftRequest{DraftID: "draft-1", Bot: fixtureBotInput(), History: []chat.DraftTurn{{Role: "user", Text: "Hi"}}, Text: "Plan my week"},
		"chat.tools.list":   chat.ToolsRequest{Provider: "openrouter", Model: "anthropic/claude-opus"},

		"chat.attachments.begin":   chat.AttachmentBegin{Name: "notes.pdf", Size: 2048},
		"chat.attachments.chunk":   chat.AttachmentChunk{ID: "att-1", Seq: 1, DataBase64: "aGVsbG8="},
		"chat.attachments.commit":  chat.AttachmentCommit{ID: "att-1"},
		"chat.attachments.discard": chat.AttachmentRef{ID: "att-1"},
		"chat.attachments.read":    chat.AttachmentRef{ID: "att-1"},

		"chat.memory.scopes.list":   bot,
		"chat.memory.scopes.create": chat.MemoryScopeCreate{Name: "Family"},
		"chat.memory.scopes.delete": chat.MemoryScopeRef{ID: "shared:family"},
		"chat.memory.entries.list": chat.MemoryListRequest{Scope: "user", Kind: chat.KindFact, IncludePending: true, IncludeInvalidated: true,
			Query: "coffee", Limit: 100},
		"chat.memory.entries.save":    chat.MemorySaveRequest{ID: "mem-1", Scope: "user", Kind: chat.KindFact, Text: "Likes coffee."},
		"chat.memory.entries.delete":  chat.MemoryEntryRef{ID: "mem-1"},
		"chat.memory.pending.resolve": chat.MemoryResolve{ID: "mem-1", Approve: true},
		"chat.knowledge.list":         bot,
		"chat.knowledge.add":          chat.KnowledgeAdd{BotID: "bot-1", AttachmentID: "att-1"},
		"chat.knowledge.remove":       chat.KnowledgeRef{BotID: "bot-1", AttachmentID: "att-1"},
		"chat.skills.pending.get":     chat.SkillRef{ID: "proposal-1"},
		"chat.skills.pending.resolve": chat.SkillResolve{ID: "proposal-1", Approve: true},
		"chat.signals.list":           bot,
		"chat.signals.delete":         chat.SignalRef{BotID: "bot-1", Key: "signal-1"},

		"agents.options": struct {
			Machine string `json:"machine"`
		}{"local"},
		"agents.start": agents.StartSpec{Kind: "claude", ProjectID: "project-1", Machine: "local", Reasoning: "high", Dir: `C:\Projects\atlas`,
			Prompt: "The login fails.", AttachmentIDs: []string{"att-1"}, Model: "opus", Mode: agents.ModeStructured, Command: "claude", Title: "Fix the login",
			PermissionMode: "yolo", ConfirmYolo: true, NewWorktree: true, Branch: "orole/fix-login", BaseRef: "main", ParentID: "task-0", Group: "group-1", Key: "key-1"},
		"agents.list": struct {
			Limit  int `json:"limit"`
			Offset int `json:"offset"`
		}{200, 400},
		"agents.get": task,
		"agents.events": struct {
			ID    string `json:"id"`
			After int64  `json:"after"`
			Limit int    `json:"limit"`
		}{"task-1", 12, 500},
		"agents.transcript": struct {
			ID    string `json:"id"`
			Limit int    `json:"limit"`
		}{"task-1", 500},
		"agents.sendMessage": struct {
			ID            string   `json:"id"`
			Text          string   `json:"text"`
			AttachmentIDs []string `json:"attachmentIds"`
			Model         string   `json:"model"`
			Reasoning     string   `json:"reasoning"`
		}{"task-1", "Add a test.", []string{"att-1"}, "opus", "high"},
		"agents.stop": task,
		"agents.approve": struct {
			ID        string `json:"id"`
			RequestID string `json:"requestId"`
			Allow     bool   `json:"allow"`
			Reason    string `json:"reason"`
		}{"task-1", "perm-1", true, "Fine"},
		"agents.answerInput": struct {
			ID        string                  `json:"id"`
			RequestID string                  `json:"requestId"`
			Answers   []agents.QuestionAnswer `json:"answers"`
			Cancel    bool                    `json:"cancel"`
		}{"task-1", "question-1", []agents.QuestionAnswer{{QuestionID: "q1", Values: []string{"sqlite"}}}, true},
		"agents.rename": struct {
			ID    string `json:"id"`
			Title string `json:"title"`
		}{"task-1", "Fix the login"},
		"agents.setPinned": struct {
			ID     string `json:"id"`
			Pinned bool   `json:"pinned"`
		}{"task-1", true},
		"agents.remove": task,

		"projects.list": none{},
		"projects.add": struct {
			Path string `json:"path"`
		}{`C:\Projects\atlas`},
		"projects.create": struct {
			Name string `json:"name"`
			Path string `json:"path"`
		}{"atlas", `C:\Projects\atlas`},
		"projects.remove": project,
		"projects.open":   project,
		"projects.setWorktreeRoot": struct {
			ID   string `json:"id"`
			Root string `json:"root"`
		}{"project-1", `C:\Projects\worktrees`},
		"worktrees.list": struct {
			ProjectID string `json:"projectId"`
		}{"project-1"},

		"policy.pending": none{},
		"policy.resolve": struct {
			ID       string `json:"id"`
			Allow    bool   `json:"allow"`
			Remember bool   `json:"remember"`
		}{"approval-1", true, true},
		"llm.providers.list":         none{},
		"llm.models":                 llm.ProviderRef{ID: "openrouter"},
		"llm.defaults.get":           none{},
		"llm.defaults.set":           fixtureDefaults(),
		"automations.approvals.list": none{},
		"automations.approve": struct {
			RunID    string `json:"runId"`
			StepID   string `json:"stepId"`
			Approved bool   `json:"approved"`
			Note     string `json:"note"`
		}{"run-1", "ask", true, "Go ahead"},
		"sandbox.handoff": sandboxRef{BotID: "bot-1"},
	}

	registered := registeredParams(t)
	out := map[string]any{}
	for method, v := range params {
		requireFull(t, v)
		if want, got := registered[method], paramShape(reflect.TypeOf(v)); want != got {
			t.Errorf("%s: the fixture has parameters %s, the handler takes %s", method, got, want)
		}
		out[method] = fullAndZero(v)
	}
	for method := range registered {
		group, _, _ := strings.Cut(method, ".")
		if _, ok := params[method]; !ok && slices.Contains([]string{"chat", "projects", "search", "settings"}, group) {
			t.Errorf("%s has no parameter fixture", method)
		}
	}
	return out
}

// registeredParams reads the parameter type of every handle(d, "method", func(ctx, p P) ...) from the source:
// many of those types have no name that a test could use.
func registeredParams(t *testing.T) map[string]string {
	paths, err := filepath.Glob("*.go")
	if err != nil {
		t.Fatal(err)
	}
	structs, params := map[string]*ast.StructType{}, map[string]ast.Expr{}
	for _, path := range paths {
		if strings.HasSuffix(path, "_test.go") {
			continue
		}
		f, err := parser.ParseFile(token.NewFileSet(), path, nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		ast.Inspect(f, func(n ast.Node) bool {
			switch n := n.(type) {
			case *ast.TypeSpec:
				if s, ok := n.Type.(*ast.StructType); ok {
					structs[n.Name.Name] = s
				}
			case *ast.CallExpr:
				if fn, ok := n.Fun.(*ast.Ident); !ok || fn.Name != "handle" || len(n.Args) != 3 {
					return true
				}
				name, isName := n.Args[1].(*ast.BasicLit)
				handler, isFunc := n.Args[2].(*ast.FuncLit)
				if isName && isFunc {
					method, _ := strconv.Unquote(name.Value)
					params[method] = handler.Type.Params.List[1].Type
				}
			}
			return true
		})
	}
	out := map[string]string{}
	for method, expr := range params {
		if id, ok := expr.(*ast.Ident); ok && structs[id.Name] != nil {
			expr = structs[id.Name]
		}
		s, ok := expr.(*ast.StructType)
		if !ok {
			out[method] = types.ExprString(expr)
			continue
		}
		var fields []string
		for _, f := range s.Fields.List {
			tag := ""
			if f.Tag != nil {
				tag, _ = strconv.Unquote(f.Tag.Value)
			}
			for _, name := range f.Names {
				fields = append(fields, name.Name+" "+types.ExprString(f.Type)+" "+tag)
			}
		}
		out[method] = "{" + strings.Join(fields, "; ") + "}"
	}
	return out
}

// paramShape writes a type the way registeredParams does: types of other packages by name, the rest by their fields.
func paramShape(typ reflect.Type) string {
	if typ.Name() != "" && typ.PkgPath() != reflect.TypeFor[none]().PkgPath() {
		return typ.String()
	}
	var fields []string
	for i := range typ.NumField() {
		f := typ.Field(i)
		typeName := strings.ReplaceAll(f.Type.String(), reflect.TypeFor[json.RawMessage]().String(), "json.RawMessage") // an alias
		fields = append(fields, f.Name+" "+typeName+" "+string(f.Tag))
	}
	return "{" + strings.Join(fields, "; ") + "}"
}

type endpointFixtures struct {
	Pipe    string            `json:"pipe"` // <SID> is the user's, <hash> the folder's
	Folders []endpointFixture `json:"folders"`
}

type endpointFixture struct {
	Dir  string `json:"dir"`
	Hash string `json:"hash"`
}

func fixtureEndpoints(t *testing.T) endpointFixtures {
	const prefix = `\\.\pipe\orole-daemon-`
	out := endpointFixtures{Pipe: prefix + "<SID>-<hash>"}
	for _, dir := range []string{
		`C:\Orole`,
		`C:\Orole\`,
		`c:\oROLE`,
		`C:/Orole/`,
		`C:\Other\..\.\Orole`,
		`C:\Orole.`, // Windows drops a trailing dot
		`C:\Data\\Été à Liège\Orole`,
		`D:\İSTANBUL\ΟΔΟΣ`, // Go lowers İ to one letter and has no final sigma
		`C:\日本語 😀\Orole`,
		`\\SERVER\Share\Orole\`,
	} {
		rest, ok := strings.CutPrefix(ipc.Endpoint(dir), prefix+"S-1-")
		hash := rest[strings.LastIndex(rest, "-")+1:]
		if !ok || len(hash) != 12 {
			t.Fatalf("unexpected endpoint for %s", dir)
		}
		out.Folders = append(out.Folders, endpointFixture{Dir: dir, Hash: hash})
	}
	return out
}

func mustJSON(v any) json.RawMessage {
	b, err := json.Marshal(v)
	if err != nil {
		panic(err)
	}
	return b
}
