//go:build windows

package cliruntime

import (
	"context"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"

	"golang.org/x/sys/windows"
)

const helperPidFile = "CLIRUNTIME_TEST_HELPER_PID"

// TestHelperHoldsTheOutput is the program behind the .cmd wrapper below, as node is behind an npm install.
func TestHelperHoldsTheOutput(t *testing.T) {
	file := os.Getenv(helperPidFile)
	if file == "" {
		t.Skip("runs only under TestACmdWrapperThatIsCutOffStopsWithItsProgram")
	}
	if err := os.WriteFile(file, []byte(strconv.Itoa(os.Getpid())), 0o600); err != nil {
		t.Fatal(err)
	}
	time.Sleep(20 * time.Second)
}

func TestACmdWrapperThatIsCutOffStopsWithItsProgram(t *testing.T) {
	dir := t.TempDir()
	pidFile := filepath.Join(dir, "pid")
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	wrapper := filepath.Join(dir, "cli.cmd")
	script := "@echo off\r\n\"" + self + "\" -test.run=TestHelperHoldsTheOutput\r\n"
	if err := os.WriteFile(wrapper, []byte(script), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv(helperPidFile, pidFile)

	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	started := time.Now()
	_, _ = execRunner(ctx, wrapper)
	took := time.Since(started)

	raw, err := os.ReadFile(pidFile)
	if err != nil {
		t.Fatalf("the program behind the wrapper never started: %v", err)
	}
	pid, err := strconv.Atoi(strings.TrimSpace(string(raw)))
	if err != nil {
		t.Fatal(err)
	}
	program, err := windows.OpenProcess(windows.SYNCHRONIZE|windows.PROCESS_TERMINATE, false, uint32(pid))
	if err == nil {
		defer windows.CloseHandle(program)
		if event, _ := windows.WaitForSingleObject(program, 3000); event != windows.WAIT_OBJECT_0 {
			_ = windows.TerminateProcess(program, 1)
			t.Errorf("the program behind the wrapper still runs after the call was cut off")
		}
	}
	if took > 8*time.Second {
		t.Errorf("the call returned after %v, long after it was cut off at 2 s", took)
	}
}
