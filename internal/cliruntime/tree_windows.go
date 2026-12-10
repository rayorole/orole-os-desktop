package cliruntime

import (
	"debug/pe"
	"sync"
	"unsafe"

	"golang.org/x/sys/windows"
)

// tree is a job object that holds a CLI and the programs it starts, so that they can be stopped at once.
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

// kill stops the programs in the tree that have no window, such as the CLI and the node behind its .cmd wrapper.
// A windowed program it opened, such as the browser with the sign-in page, keeps running with the person's tabs.
func (t *tree) kill() {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.h == 0 {
		return
	}
	seen := map[uint32]bool{}
	// A program can start another while the others are being stopped, so look again until no new one shows up.
	for range 5 {
		fresh := false
		for _, pid := range t.members() {
			if !seen[pid] {
				seen[pid], fresh = true, true
				t.stopMember(pid)
			}
		}
		if !fresh {
			return
		}
	}
}

// processIDList is JOBOBJECT_BASIC_PROCESS_ID_LIST with room for 1024 programs.
type processIDList struct {
	assigned, listed uint32
	ids              [1024]uintptr
}

func (t *tree) members() []uint32 {
	var list processIDList
	// With more programs than fit, Windows still fills the list and says how many it listed.
	_ = windows.QueryInformationJobObject(t.h, windows.JobObjectBasicProcessIdList,
		uintptr(unsafe.Pointer(&list)), uint32(unsafe.Sizeof(list)), nil)
	pids := make([]uint32, 0, list.listed)
	for _, id := range list.ids[:min(int(list.listed), len(list.ids))] {
		pids = append(pids, uint32(id))
	}
	return pids
}

// stopMember stops a program of the tree unless it has a window.
func (t *tree) stopMember(pid uint32) {
	p, err := windows.OpenProcess(windows.PROCESS_QUERY_LIMITED_INFORMATION|windows.PROCESS_TERMINATE, false, pid)
	if err != nil {
		return
	}
	defer windows.CloseHandle(p)
	// The pid may have ended and gone to another program since the job listed it.
	if !inJob(p, t.h) || windowed(p) {
		return
	}
	_ = windows.TerminateProcess(p, 1)
}

var procIsProcessInJob = windows.NewLazySystemDLL("kernel32.dll").NewProc("IsProcessInJob")

func inJob(p, job windows.Handle) bool {
	var in int32
	ok, _, _ := procIsProcessInJob.Call(uintptr(p), uintptr(job), uintptr(unsafe.Pointer(&in)))
	return ok != 0 && in != 0
}

// windowed says whether the program is built as a windowed one (GUI subsystem), as browsers are.
func windowed(p windows.Handle) bool {
	name := make([]uint16, windows.MAX_LONG_PATH)
	size := uint32(len(name))
	if windows.QueryFullProcessImageName(p, 0, &name[0], &size) != nil {
		return false
	}
	f, err := pe.Open(windows.UTF16ToString(name[:size]))
	if err != nil {
		return false
	}
	defer f.Close()
	switch h := f.OptionalHeader.(type) {
	case *pe.OptionalHeader64:
		return h.Subsystem == pe.IMAGE_SUBSYSTEM_WINDOWS_GUI
	case *pe.OptionalHeader32:
		return h.Subsystem == pe.IMAGE_SUBSYSTEM_WINDOWS_GUI
	}
	return false
}

func (t *tree) close() {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.h != 0 {
		_ = windows.CloseHandle(t.h)
		t.h = 0
	}
}
