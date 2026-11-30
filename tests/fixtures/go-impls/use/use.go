// Package use implements iface.Runner from a second package.
package use

import "example.com/impls/iface"

// Plain declares the method itself, outside any test file.
type Plain struct{}

// Run implements iface.Runner.
func (Plain) Run(*iface.Opts) error { return nil }
