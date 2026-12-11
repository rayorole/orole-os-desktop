//go:build !windows

package cliruntime

// tree does nothing here: Cancel stops the CLI itself, and WaitDelay ends the wait for its output.
type tree struct{}

func newTree() *tree { return &tree{} }

func (*tree) add(int) {}
func (*tree) kill()   {}
func (*tree) close()  {}
