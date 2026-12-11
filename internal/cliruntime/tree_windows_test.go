//go:build windows

package cliruntime

import (
	"context"
	"encoding/binary"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"

	"golang.org/x/sys/windows"
)

const (
	windowedCopyEnv = "CLIRUNTIME_TEST_WINDOWED_COPY"
	windowedPidEnv  = "CLIRUNTIME_TEST_WINDOWED_PID"
	opensPidEnv     = "CLIRUNTIME_TEST_OPENS_PID"
	windowedWaitEnv = "CLIRUNTIME_TEST_WINDOWED_WAITS"
)

// TestHelperOpensAWindowedProgram plays a CLI that opens the browser the way npm's open package does.
func TestHelperOpensAWindowedProgram(t *testing.T) {
	if os.Getenv(opensPidEnv) == "" {
		t.Skip("runs only under TestACutOffCliLeavesTheBrowserItOpenedRunning")
	}
	line, err := windows.UTF16PtrFromString(`"` + os.Getenv(windowedCopyEnv) + `" -test.run=TestHelperWindowedProgramWaits`)
	if err != nil {
		t.Fatal(err)
	}
	// No busy pointer on the owner's screen while the windowed program starts.
	si := &windows.StartupInfo{Flags: 0x80} // STARTF_FORCEOFFFEEDBACK
	si.Cb = uint32(binary.Size(*si))
	var pi windows.ProcessInformation
	if err := windows.CreateProcess(nil, line, nil, nil, false, windows.DETACHED_PROCESS, nil, nil, si, &pi); err != nil {
		t.Fatal(err)
	}
	windows.CloseHandle(pi.Thread)
	windows.CloseHandle(pi.Process)
	writePid(t, os.Getenv(windowedPidEnv), int(pi.ProcessId))
	writePid(t, os.Getenv(opensPidEnv), os.Getpid())
	time.Sleep(20 * time.Second)
}

// TestHelperWindowedProgramWaits stands in for the browser.
func TestHelperWindowedProgramWaits(t *testing.T) {
	if os.Getenv(windowedWaitEnv) == "" {
		t.Skip("runs only under TestACutOffCliLeavesTheBrowserItOpenedRunning")
	}
	time.Sleep(20 * time.Second)
}

func TestACutOffCliLeavesTheBrowserItOpenedRunning(t *testing.T) {
	dir := t.TempDir()
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	windowed := filepath.Join(dir, "browser.exe")
	writeWindowedCopy(t, self, windowed)
	wrapper := filepath.Join(dir, "cli.cmd")
	script := "@echo off\r\n\"" + self + "\" -test.run=TestHelperOpensAWindowedProgram\r\n"
	if err := os.WriteFile(wrapper, []byte(script), 0o600); err != nil {
		t.Fatal(err)
	}
	opensFile, windowedFile := filepath.Join(dir, "cli.pid"), filepath.Join(dir, "browser.pid")
	t.Setenv(windowedCopyEnv, windowed)
	t.Setenv(windowedPidEnv, windowedFile)
	t.Setenv(opensPidEnv, opensFile)
	t.Setenv(windowedWaitEnv, "1")

	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	_, _ = execRunner(ctx, wrapper)

	browser := openStarted(t, windowedFile)
	if browser == 0 {
		t.Fatal("the browser never started")
	}
	cli := openStarted(t, opensFile)
	if cli != 0 && !endsWithin(cli, 3*time.Second) {
		t.Errorf("the cli still runs after the call was cut off")
	}
	if endsWithin(browser, 0) {
		t.Errorf("the browser the cli opened was stopped with it")
	}
}

// openStarted opens the process whose id a helper wrote, and stops it when the test ends.
func openStarted(t *testing.T, file string) windows.Handle {
	t.Helper()
	raw, err := os.ReadFile(file)
	if err != nil {
		return 0
	}
	pid, err := strconv.Atoi(strings.TrimSpace(string(raw)))
	if err != nil {
		t.Fatal(err)
	}
	h, err := windows.OpenProcess(windows.SYNCHRONIZE|windows.PROCESS_TERMINATE, false, uint32(pid))
	if err != nil {
		return 0
	}
	t.Cleanup(func() {
		_ = windows.TerminateProcess(h, 1)
		windows.CloseHandle(h)
	})
	return h
}

func endsWithin(h windows.Handle, d time.Duration) bool {
	event, _ := windows.WaitForSingleObject(h, uint32(d.Milliseconds()))
	return event == windows.WAIT_OBJECT_0
}

func writePid(t *testing.T, file string, pid int) {
	t.Helper()
	if err := os.WriteFile(file, []byte(strconv.Itoa(pid)), 0o600); err != nil {
		t.Fatal(err)
	}
}

// writeWindowedCopy copies a program and marks the copy as a windowed one, as a browser is.
func writeWindowedCopy(t *testing.T, from, to string) {
	t.Helper()
	raw, err := os.ReadFile(from)
	if err != nil {
		t.Fatal(err)
	}
	// Subsystem sits 68 bytes into the optional header, which follows the 4-byte signature and 20-byte file header.
	at := int(binary.LittleEndian.Uint32(raw[0x3c:])) + 4 + 20 + 68
	binary.LittleEndian.PutUint16(raw[at:], 2) // IMAGE_SUBSYSTEM_WINDOWS_GUI
	if err := os.WriteFile(to, raw, 0o700); err != nil {
		t.Fatal(err)
	}
}

// A pid listed from the job can be reused by another program before it is stopped; that program must live on.
func TestATreeLeavesAProgramOutsideItRunning(t *testing.T) {
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	outsider := exec.Command(self, "-test.run=TestHelperWindowedProgramWaits")
	outsider.Env = append(os.Environ(), windowedWaitEnv+"=1")
	outsider.SysProcAttr = &syscall.SysProcAttr{HideWindow: true, CreationFlags: windows.CREATE_NO_WINDOW}
	if err := outsider.Start(); err != nil {
		t.Fatal(err)
	}
	h := openStarted(t, writtenPid(t, outsider.Process.Pid))
	group := newTree()
	defer group.close()

	group.stopMember(uint32(outsider.Process.Pid))

	if endsWithin(h, 500*time.Millisecond) {
		t.Errorf("a program that is not in the tree was stopped")
	}
}

// writtenPid writes a pid to a file for openStarted.
func writtenPid(t *testing.T, pid int) string {
	t.Helper()
	file := filepath.Join(t.TempDir(), "outsider.pid")
	writePid(t, file, pid)
	return file
}
