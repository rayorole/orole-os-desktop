// Package daemon wires orole-daemon: database, IPC server, and services.
package daemon

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"net"
	"os"
	"path/filepath"
	"runtime"
	"sync"
	"time"

	oroleos "github.com/rayorole/orole-os-desktop"
	"github.com/rayorole/orole-os-desktop/internal/agents"
	"github.com/rayorole/orole-os-desktop/internal/automations"
	"github.com/rayorole/orole-os-desktop/internal/chat"
	"github.com/rayorole/orole-os-desktop/internal/chat/memory"
	"github.com/rayorole/orole-os-desktop/internal/cliruntime"
	"github.com/rayorole/orole-os-desktop/internal/daemon/api"
	"github.com/rayorole/orole-os-desktop/internal/database"
	"github.com/rayorole/orole-os-desktop/internal/dictation"
	"github.com/rayorole/orole-os-desktop/internal/events"
	"github.com/rayorole/orole-os-desktop/internal/gateway"
	"github.com/rayorole/orole-os-desktop/internal/ipc"
	"github.com/rayorole/orole-os-desktop/internal/jarvis"
	"github.com/rayorole/orole-os-desktop/internal/llm"
	"github.com/rayorole/orole-os-desktop/internal/llm/manifest"
	"github.com/rayorole/orole-os-desktop/internal/machines"
	"github.com/rayorole/orole-os-desktop/internal/mcp"
	"github.com/rayorole/orole-os-desktop/internal/notifications"
	"github.com/rayorole/orole-os-desktop/internal/plugins"
	"github.com/rayorole/orole-os-desktop/internal/policy"
	"github.com/rayorole/orole-os-desktop/internal/projects"
	"github.com/rayorole/orole-os-desktop/internal/sandbox"
	"github.com/rayorole/orole-os-desktop/internal/skills"
	"github.com/rayorole/orole-os-desktop/internal/systemmetrics"
	"github.com/rayorole/orole-os-desktop/internal/terminals"
	"github.com/rayorole/orole-os-desktop/migrations"
)

// ErrRunning means that another daemon already serves the data folder.
var ErrRunning = errors.New("another daemon is running for this data folder")

// Daemon is the long-lived background controller.
type Daemon struct {
	DataDir     string
	Log         *slog.Logger
	DB          *database.DB
	IPC         *ipc.Server
	Terminals   *terminals.Manager
	Projects    *projects.Service
	Events      *events.Bus
	Automations *automations.Engine
	MCP         *mcp.Manager
	Policy      *policy.Engine
	Machines    *machines.Manager
	Plugins     *plugins.Manager
	// CLI finds, installs and reads the sign-in state of the Claude, Codex and Grok CLIs (svc_cliruntime.go).
	CLI *cliruntime.Manager
	// LLM resolves provider credentials and models (svc_llm.go); registered before Chat.
	LLM llm.Service
	// LLMManifests stores declarative OpenAI-compatible providers and their trust (svc_llm_manifests.go).
	LLMManifests *manifest.Service
	// Dictation is local speech recognition for the composers (svc_dictation.go).
	Dictation *dictation.Service
	// Chat owns bots, conversations and runs (svc_chat.go).
	Chat *chat.Manager
	// ChatMemory is the chat memory subsystem attached to Chat (svc_chat_memory.go).
	ChatMemory *memory.Store
	// Jarvis places and takes the owner's phone calls for bots (svc_jarvis.go).
	Jarvis *jarvis.Service
	// Ntfy pushes notifications to an ntfy server when the user switched it on (svc_notifications.go).
	Ntfy *notifications.Ntfy
	// Sandbox runs one local VM per bot (svc_sandbox.go). sandboxLife is the lifetime of its background setup,
	// downloads, deletes and startup sweep (sandboxStart); sandboxStop ends them and sandboxWG waits for them;
	// sandboxClosing (under sandboxMu) refuses new ones once shutdown began. sandboxStore is its table.
	Sandbox        *sandbox.Manager
	sandboxLife    context.Context
	sandboxStop    context.CancelFunc
	sandboxStart   func()
	sandboxMu      sync.Mutex
	sandboxClosing bool
	sandboxWG      sync.WaitGroup
	sandboxStore   *sandbox.Store
	// sandboxScreens relays the live screens of open Computer tabs and sandboxViewers holds their viewer leases
	// (svc_sandbox_streams.go); sandboxPTYMu makes concurrent sandbox.pty.open calls share one terminal per bot.
	sandboxScreens *sandbox.ScreenHub
	sandboxViewers *sandbox.ViewerLeases
	sandboxPTYMu   sync.Mutex
	// handoffsOnce/handoffsSet hold the bots waiting for the user to take over their computer
	// (ask_user_to_take_over; use d.handoffs()). takeoverMu orders the Take over and Done handlers with the start
	// of a wait, so a wait sees whether the user holds the computer at the moment it registers.
	handoffsOnce sync.Once
	handoffsSet  *sandbox.Handoffs
	// activityOnce/activitySet keep what bots did on their computers for the Computer pane (use d.activity()).
	activityOnce sync.Once
	activitySet  *sandbox.Activity
	takeoverMu   sync.Mutex

	Metrics *systemmetrics.Sampler
	// Skills is the central skill registry and Gateway the MCP gateway hub behind the
	// `orole-daemon mcp-gateway` processes (svc_skills.go). gatewayExe is this executable.
	Skills     *skills.Store
	Gateway    *gateway.Hub
	gatewayExe string
	hub        *skills.Hub // skills.sh catalogue and installer (svc_skills.go)
	syncMu     sync.Mutex  // serializes native skill/MCP-config syncs
	// Agents runs coding-agent sessions; agentsStart runs crash recovery when Run starts, agentsShutdown on exit.
	Agents                      *agents.Manager
	agentsStart, agentsShutdown func()
	gh                          *ghService  // GitHub service; agents publish through its client
	notices                     *appNotices // reports tasks, bots, flows and approvals to the notification center
	Token                       string
	Endpoint                    string
	ln                          net.Listener // held from New until cleanup, so one daemon uses the data folder
	started                     time.Time
	stop                        chan struct{}
	stopOnce                    sync.Once
}

// New takes the endpoint, opens state and registers services. Clients that connect now wait until Run serves them.
// It returns ErrRunning, without touching the database or the token file, when another daemon holds the endpoint.
func New(dataDir string, log *slog.Logger) (*Daemon, error) {
	buf := make([]byte, 32)
	if _, err := rand.Read(buf); err != nil {
		return nil, err
	}
	d := &Daemon{DataDir: dataDir, Log: log, Token: hex.EncodeToString(buf), started: time.Now(), stop: make(chan struct{})}
	d.Endpoint = ipc.Endpoint(dataDir)
	ln, err := ipc.Listen(d.Endpoint)
	if errors.Is(err, ipc.ErrInUse) {
		return nil, fmt.Errorf("%w: %w", ErrRunning, err)
	}
	if err != nil {
		return nil, fmt.Errorf("listen %s: %w", d.Endpoint, err)
	}
	d.ln = ln
	// Readable by this user only.
	if err := os.WriteFile(api.TokenPath(dataDir), []byte(d.Token), 0o600); err != nil {
		d.release()
		return nil, fmt.Errorf("token: %w", err)
	}
	if d.DB, err = database.Open(filepath.Join(dataDir, "orole.db"), migrations.FS); err != nil {
		d.release()
		return nil, fmt.Errorf("database: %w", err)
	}
	d.IPC = ipc.NewServer(d.Token, oroleos.Version, os.Getpid(), log)
	d.Terminals = terminals.NewManager(terminals.NewBackend(), termSink{d})
	d.Events = events.NewBus()
	d.registerServices()
	return d, nil
}

// Run serves IPC until ctx is done or shutdown is requested.
func (d *Daemon) Run(ctx context.Context) error {
	if d.MCP != nil {
		if err := d.MCP.Start(ctx); err != nil {
			d.cleanup()
			return fmt.Errorf("mcp: %w", err)
		}
	}
	if d.agentsStart != nil {
		d.agentsStart()
	}
	if d.sandboxStart != nil {
		d.sandboxStart() // deletes computers of archived bots
	}
	if d.Automations != nil {
		if err := d.Automations.Start(ctx); err != nil {
			d.cleanup()
			return fmt.Errorf("automations: %w", err)
		}
	}
	if d.Jarvis != nil {
		d.Jarvis.Start(ctx)
	}
	d.notices.reconcile()
	d.Log.Info("daemon listening", "endpoint", d.Endpoint, "version", oroleos.Version, "pid", os.Getpid(), "go", runtime.Version())
	errc := make(chan error, 1)
	go func() { errc <- d.IPC.Serve(d.ln) }()
	select {
	case <-ctx.Done():
	case <-d.stop:
	case err := <-errc:
		d.cleanup()
		return err
	}
	d.cleanup()
	return nil
}

// release gives up the endpoint. The token file goes first: after that a new daemon may write its own.
func (d *Daemon) release() {
	if token, err := api.ReadToken(d.DataDir); err == nil && token == d.Token {
		os.Remove(api.TokenPath(d.DataDir))
	}
	d.ln.Close()
}

func (d *Daemon) cleanup() {
	d.release()
	d.IPC.CloseAll()
	if d.Automations != nil {
		d.Automations.Close()
	}
	if d.agentsShutdown != nil {
		d.agentsShutdown()
	}
	if d.Jarvis != nil {
		d.Jarvis.Close() // before Chat.Close (voice turns run in chat) and notices.close (it reports there)
	}
	d.notices.close() // after the runtimes stopped: drains what they reported last
	if d.ChatMemory != nil {
		d.ChatMemory.Close() // cancels in-flight consolidation so Chat.Close does not wait on a model call
	}
	if d.Chat != nil {
		d.Chat.Close()
	}
	d.shutdownSandbox() // after Chat.Close: no bot turn uses a computer any more; before DB.Close: the Store writes on stop
	if d.Plugins != nil {
		d.Plugins.Close()
	}
	if d.LLMManifests != nil {
		d.LLMManifests.Close() // cancels in-flight provider requests built from manifests
	}
	if d.MCP != nil {
		d.MCP.Close()
	}
	if d.Machines != nil {
		d.Machines.Close()
	}
	if d.Dictation != nil {
		d.Dictation.Close() // stops downloads and the speech engine helper
	}
	d.Terminals.Shutdown()
	d.DB.Close()
	d.Log.Info("daemon stopped")
}

// Shutdown asks Run to return.
func (d *Daemon) Shutdown() { d.stopOnce.Do(func() { close(d.stop) }) }

type termSink struct{ d *Daemon }

type outputEvent struct {
	ID   string `json:"id"`
	Seq  uint64 `json:"seq"`
	Data []byte `json:"data"` // base64 in JSON
}

func (t termSink) Output(id string, seq uint64, data []byte) {
	t.d.IPC.Publish("terminal.output", outputEvent{id, seq, data})
}
func (t termSink) Changed(info terminals.Info) { t.d.IPC.Publish("terminal.changed", info) }

// Removed tells the GUI that the manager reaped an exited session.
func (t termSink) Removed(id string) {
	t.d.IPC.Publish("terminal.removed", map[string]string{"id": id})
}

// handle registers a typed method.
func handle[P any, R any](d *Daemon, name string, f func(ctx context.Context, p P) (R, error)) {
	d.IPC.Handle(name, func(ctx context.Context, raw json.RawMessage) (any, error) {
		var p P
		if len(raw) > 0 {
			if err := json.Unmarshal(raw, &p); err != nil {
				return nil, &ipc.Error{Code: ipc.CodeBadRequest, Message: err.Error()}
			}
		}
		return f(ctx, p)
	})
}

type none struct{}
