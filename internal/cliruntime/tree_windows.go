package cliruntime

import (
	"sync"

	"golang.org/x/sys/windows"
)

// tree is a job object that holds a CLI and the programs it starts, so that all of them can be stopped at once.
// Closing it leaves them running: only a cut-off call stops them.
type tree struct {
	mu sync.Mutex
	h  windows.Handle
}

// newTree gives a tree that does nothing when Windows cannot make the job; Cancel then stops only the CLI itself.
func newTree() *tree {
	h, err := windows.CreateJobObject(nil, nil)
	if err != nil {
		return &tree{}
	}
	return &tree{h: h}
}

// add puts the process and the programs it starts from now on into the tree.
func (t *tree) add(pid int) {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.h == 0 {
		return
	}
	process, err := windows.OpenProcess(windows.PROCESS_SET_QUOTA|windows.PROCESS_TERMINATE, false, uint32(pid))
	if err != nil {
		return
	}
	defer windows.CloseHandle(process)
	_ = windows.AssignProcessToJobObject(t.h, process)
}

func (t *tree) kill() {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.h != 0 {
		_ = windows.TerminateJobObject(t.h, 1)
	}
}

func (t *tree) close() {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.h != 0 {
		_ = windows.CloseHandle(t.h)
		t.h = 0
	}
}
