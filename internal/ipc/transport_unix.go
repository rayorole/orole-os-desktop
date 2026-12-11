//go:build !windows

package ipc

import (
	"context"
	"errors"
	"fmt"
	"net"
	"os"
	"path/filepath"
	"syscall"
)

// Endpoint returns the per-user unix socket path inside dataDir (mode 0700).
func Endpoint(dataDir string) string { return filepath.Join(dataDir, "daemon.sock") }

// Listen creates a unix socket readable only by the current user. It returns
// ErrInUse when another listener has it.
func Listen(endpoint string) (net.Listener, error) {
	// A crash leaves the socket file behind, so a lock tells whether it is still in use.
	lock, err := os.OpenFile(endpoint+".lock", os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		return nil, err
	}
	if err := syscall.Flock(int(lock.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		lock.Close()
		if errors.Is(err, syscall.EWOULDBLOCK) {
			return nil, fmt.Errorf("%w: %s", ErrInUse, endpoint)
		}
		return nil, err
	}
	_ = os.Remove(endpoint)
	ln, err := net.Listen("unix", endpoint)
	if err != nil {
		lock.Close()
		return nil, err
	}
	if err := os.Chmod(endpoint, 0o600); err != nil {
		ln.Close()
		lock.Close()
		return nil, err
	}
	return &lockedListener{ln, lock}, nil
}

type lockedListener struct {
	net.Listener
	lock *os.File
}

func (l *lockedListener) Close() error {
	err := l.Listener.Close()
	l.lock.Close()
	return err
}

// Dial connects to the socket.
func Dial(endpoint string) Dialer {
	return func(ctx context.Context) (net.Conn, error) {
		var d net.Dialer
		return d.DialContext(ctx, "unix", endpoint)
	}
}
