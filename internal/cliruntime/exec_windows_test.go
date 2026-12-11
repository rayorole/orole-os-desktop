//go:build windows

package cliruntime

import (
	"context"
	"os"
	"os/exec"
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

const leftPidEnv = "CLIRUNTIME_TEST_LEFT_PID"

// TestHelperLeavesAProgramOnTheOutput signs in fine and exits, leaving a program that inherited its output, as an
// updater may.
func TestHelperLeavesAProgramOnTheOutput(t *testing.T) {
	file := os.Getenv(leftPidEnv)
	if file == "" {
		t.Skip("runs only under TestACliThatExitsFineIsFineWhileAProgramItLeftHoldsTheOutput")
	}
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	left := exec.Command(self, "-test.run=TestHelperHoldsTheOutput")
	left.Stdout, left.Stderr = os.Stdout, os.Stderr
	left.Env = append(os.Environ(), helperPidFile+"="+file, leftPidEnv+"=")
	if err := left.Start(); err != nil {
		t.Fatal(err)
	}
	for start := time.Now(); time.Since(start) < 10*time.Second; time.Sleep(50 * time.Millisecond) {
		if _, err := os.Stat(file); err == nil {
			return
		}
	}
	t.Fatal("the program left behind never started")
}

func TestACliThatExitsFineIsFineWhileAProgramItLeftHoldsTheOutput(t *testing.T) {
	dir := t.TempDir()
	pidFile := filepath.Join(dir, "pid")
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	wrapper := filepath.Join(dir, "cli.cmd")
	script := "@echo off\r\n\"" + self + "\" -test.run=TestHelperLeavesAProgramOnTheOutput\r\n"
	if err := os.WriteFile(wrapper, []byte(script), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv(leftPidEnv, pidFile)
	t.Cleanup(func() {
		raw, err := os.ReadFile(pidFile)
		if err != nil {
			return
		}
		pid, _ := strconv.Atoi(strings.TrimSpace(string(raw)))
		if h, err := windows.OpenProcess(windows.PROCESS_TERMINATE, false, uint32(pid)); err == nil {
			_ = windows.TerminateProcess(h, 1)
			windows.CloseHandle(h)
		}
	})

	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	if out, err := execRunner(ctx, wrapper); err != nil {
		t.Fatalf("a cli that exited fine failed with %v (output %q)", err, out)
	}
}
