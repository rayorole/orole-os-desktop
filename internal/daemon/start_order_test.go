package daemon_test

import (
	"context"
	"errors"
	"io"
	"log/slog"
	"os"
	"path/filepath"
	"slices"
	"testing"
	"time"

	"github.com/rayorole/orole-os-desktop/internal/daemon"
	"github.com/rayorole/orole-os-desktop/internal/daemon/api"
	"github.com/rayorole/orole-os-desktop/internal/daemon/control"
	"github.com/rayorole/orole-os-desktop/internal/ipc"
)

func dataDir(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	t.Setenv("OROLE_HOME", dir)
	return dir
}

func newDaemon(dir string) (*daemon.Daemon, error) {
	return daemon.New(dir, slog.New(slog.NewTextHandler(io.Discard, nil)))
}

// run serves d until the returned stop is called; the test end stops it too.
func run(t *testing.T, d *daemon.Daemon) (stop func()) {
	t.Helper()
	done := make(chan struct{})
	go func() {
		defer close(done)
		if err := d.Run(context.Background()); err != nil {
			t.Errorf("run: %v", err)
		}
	}()
	stop = func() { d.Shutdown(); <-done }
	t.Cleanup(stop)
	return stop
}

func migrationRows(t *testing.T, d *daemon.Daemon) (out [][2]int64) {
	t.Helper()
	rows, err := d.DB.Query(`SELECT version, applied_at FROM schema_migrations ORDER BY version`)
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	for rows.Next() {
		var r [2]int64
		if err := rows.Scan(&r[0], &r[1]); err != nil {
			t.Fatal(err)
		}
		out = append(out, r)
	}
	if err := rows.Err(); err != nil {
		t.Fatal(err)
	}
	return out
}

func TestSecondDaemonDoesNotTouchDatabase(t *testing.T) {
	dir := dataDir(t)
	d, err := newDaemon(dir)
	if err != nil {
		t.Fatal(err)
	}
	run(t, d)
	if _, err := d.DB.Exec(`INSERT INTO bots(id, name, created_at, updated_at) VALUES('b1', 'Bot', 1, 1);
		INSERT INTO messages(id, bot_id, seq, role, status, created_at) VALUES('m1', 'b1', 1, 'assistant', 'running', 1)`); err != nil {
		t.Fatal(err)
	}
	migrations := migrationRows(t, d)

	if _, err := newDaemon(dir); !errors.Is(err, daemon.ErrRunning) {
		t.Errorf("second daemon: want ErrRunning, got %v", err)
	}

	var status string
	if err := d.DB.QueryRow(`SELECT status FROM messages WHERE id='m1'`).Scan(&status); err != nil || status != "running" {
		t.Errorf("the reply of the running daemon is now %q (%v)", status, err)
	}
	if got := migrationRows(t, d); !slices.Equal(got, migrations) {
		t.Errorf("migrations changed from %v to %v", migrations, got)
	}
	if token, err := api.ReadToken(dir); err != nil || token != d.Token {
		t.Errorf("the token file no longer holds the running daemon's token (%v)", err)
	}
	if _, err := control.Running(context.Background(), dir); err != nil {
		t.Errorf("the first daemon no longer answers: %v", err)
	}
}

func TestRefusedDaemonCreatesNoFiles(t *testing.T) {
	dir := dataDir(t)
	ln, err := ipc.Listen(ipc.Endpoint(dir)) // a daemon that has not opened its database yet
	if err != nil {
		t.Fatal(err)
	}
	defer ln.Close()
	if err := os.WriteFile(api.TokenPath(dir), []byte("first"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := newDaemon(dir); !errors.Is(err, daemon.ErrRunning) {
		t.Errorf("want ErrRunning, got %v", err)
	}
	if _, err := os.Stat(filepath.Join(dir, "orole.db")); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("the refused daemon opened the database (%v)", err)
	}
	if token, err := api.ReadToken(dir); err != nil || token != "first" {
		t.Errorf("token file: %q, %v", token, err)
	}
}

func TestDaemonsStartedTogetherLeaveOne(t *testing.T) {
	dir := dataDir(t)
	type result struct {
		d   *daemon.Daemon
		err error
	}
	results := make(chan result)
	for range 4 {
		go func() { d, err := newDaemon(dir); results <- result{d, err} }()
	}
	var winners []*daemon.Daemon
	for range 4 {
		if r := <-results; r.err == nil {
			winners = append(winners, r.d)
		} else if !errors.Is(r.err, daemon.ErrRunning) {
			t.Errorf("want ErrRunning, got %v", r.err)
		}
	}
	if len(winners) != 1 {
		t.Fatalf("%d daemons started on one data folder", len(winners))
	}
	run(t, winners[0])
	if _, err := control.Running(context.Background(), dir); err != nil {
		t.Fatalf("the remaining daemon does not answer: %v", err)
	}
}

func TestFailedStartReleasesEndpointAndToken(t *testing.T) {
	dir := dataDir(t)
	db := filepath.Join(dir, "orole.db")
	if err := os.Mkdir(db, 0o700); err != nil { // a folder cannot be opened as a database
		t.Fatal(err)
	}
	if _, err := newDaemon(dir); err == nil || errors.Is(err, daemon.ErrRunning) {
		t.Fatalf("want a database error, got %v", err)
	}
	if _, err := os.Stat(api.TokenPath(dir)); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("token file left behind (%v)", err)
	}
	if err := os.Remove(db); err != nil {
		t.Fatal(err)
	}
	d, err := newDaemon(dir)
	if err != nil {
		t.Fatalf("start after a failed start: %v", err)
	}
	run(t, d)
}

func TestTokenFileOnlyRemovedByItsOwner(t *testing.T) {
	dir := dataDir(t)
	start := func() (stop func()) {
		d, err := newDaemon(dir)
		if err != nil {
			t.Fatal(err)
		}
		stop = run(t, d)
		if _, err := control.Running(context.Background(), dir); err != nil {
			t.Fatal(err)
		}
		return stop
	}

	stop := start()
	if err := os.WriteFile(api.TokenPath(dir), []byte("another daemon"), 0o600); err != nil {
		t.Fatal(err)
	}
	stop()
	if token, err := api.ReadToken(dir); err != nil || token != "another daemon" {
		t.Errorf("another daemon's token file: %q, %v", token, err)
	}

	stop = start()
	stop()
	if _, err := os.Stat(api.TokenPath(dir)); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("the daemon left its own token file behind (%v)", err)
	}
}

func TestNoRequestServedBeforeServicesAreReady(t *testing.T) {
	dir := dataDir(t)
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	c := control.NewClient(dir, "early")
	defer c.Close()
	hello := make(chan error, 1)
	go func() {
		// The token file appears early in New, so this client connects while services register.
		for {
			if _, err := os.Stat(api.TokenPath(dir)); err == nil {
				break
			}
			if ctx.Err() != nil {
				hello <- ctx.Err()
				return
			}
			time.Sleep(time.Millisecond)
		}
		hello <- c.Connect(ctx)
	}()

	d, err := newDaemon(dir)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(api.TokenPath(dir)); err != nil {
		t.Errorf("no token for clients that connect during New: %v", err)
	}
	select {
	case err := <-hello:
		t.Errorf("hello answered before Run: %v", err)
		hello <- err
	case <-time.After(300 * time.Millisecond):
	}
	run(t, d)
	if err := <-hello; err != nil {
		t.Fatalf("early client: %v", err)
	}
	var bots []any
	if err := c.Call(ctx, "chat.bots.list", struct{}{}, &bots); err != nil {
		t.Fatalf("first request of the early client: %v", err)
	}
}
