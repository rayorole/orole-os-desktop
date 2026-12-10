package daemon_test

import (
	"context"
	"io"
	"log/slog"
	"os"
	"path/filepath"
	"runtime"
	"testing"
	"time"

	"github.com/rayorole/orole-os-desktop/internal/cliruntime"
	"github.com/rayorole/orole-os-desktop/internal/daemon"
	"github.com/rayorole/orole-os-desktop/internal/daemon/control"
)

// Signing in happens in the browser and takes as long as a person needs, so it has more time than other calls.
func TestASignInMayTakeLongerThanOtherCalls(t *testing.T) {
	cli := filepath.Join(t.TempDir(), "claude")
	script := "#!/bin/sh\ncase \"$1 $2\" in\n\"auth login\") sleep 2;;\n\"auth status\") echo '{\"loggedIn\":true}';;\n*) echo 2.1.0;;\nesac\n"
	if runtime.GOOS == "windows" {
		cli += ".cmd"
		script = "@echo off\r\nif \"%2\"==\"login\" goto login\r\nif \"%2\"==\"status\" goto status\r\necho 2.1.0\r\nexit /b 0\r\n" +
			":login\r\nping -n 3 127.0.0.1 >nul\r\nexit /b 0\r\n:status\r\necho {\"loggedIn\":true}\r\n"
	}
	if err := os.WriteFile(cli, []byte(script), 0o700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("OROLE_CLAUDE_PATH", cli)
	dir := t.TempDir()
	d, err := daemon.New(dir, slog.New(slog.NewTextHandler(io.Discard, nil)))
	if err != nil {
		t.Fatal(err)
	}
	d.IPC.CallTimeout = time.Second
	done := make(chan error, 1)
	go func() { done <- d.Run(context.Background()) }()
	defer func() {
		d.Shutdown()
		if err := <-done; err != nil {
			t.Error(err)
		}
	}()
	ctx, cancel := context.WithTimeout(context.Background(), 40*time.Second)
	defer cancel()
	c := control.NewClient(dir, "cli-login-test")
	defer c.Close()
	for {
		if err = c.Connect(ctx); err == nil {
			break
		}
		select {
		case <-ctx.Done():
			t.Fatal(err)
		case <-time.After(20 * time.Millisecond):
		}
	}
	var st cliruntime.Status
	if err := c.Call(ctx, "cli.providers.login", map[string]string{"id": cliruntime.Claude}, &st); err != nil {
		t.Fatal(err)
	}
	if st.Auth != cliruntime.SignedIn {
		t.Fatalf("after the sign-in: %+v", st)
	}
}
