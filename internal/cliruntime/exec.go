package cliruntime

import (
	"bytes"
	"context"
	"errors"
	"os/exec"
	"time"
)

// waitDelay bounds the wait for output after a CLI ended or was stopped: a program it started may hold it open.
const waitDelay = 3 * time.Second

// Runner runs a CLI to completion and returns its combined output. A non-zero exit is an error, but the output
// is still returned: some CLIs print their answer ("Not logged in") and then exit 1.
type Runner func(ctx context.Context, path string, args ...string) (string, error)

// execRunner stops the CLI and the windowless programs it started when ctx ends. An npm install is a .cmd wrapper,
// so stopping only the process it started would leave the real CLI running.
func execRunner(ctx context.Context, path string, args ...string) (string, error) {
	cmd := exec.CommandContext(ctx, path, args...)
	HideWindow(cmd)
	var out bytes.Buffer
	cmd.Stdout, cmd.Stderr = &out, &out
	cmd.WaitDelay = waitDelay
	group := newTree()
	defer group.close()
	cmd.Cancel = func() error {
		group.kill()
		return cmd.Process.Kill()
	}
	if err := cmd.Start(); err != nil {
		return "", err
	}
	group.add(cmd.Process.Pid)
	err := cmd.Wait()
	if errors.Is(err, exec.ErrWaitDelay) && cmd.ProcessState != nil && cmd.ProcessState.Success() {
		// The CLI finished fine; only a program it left behind still held its output.
		err = nil
	}
	return out.String(), err
}
