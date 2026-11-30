package use

import "example.com/impls/iface"

// Direct declares the method itself, in a test file.
type Direct struct{}

// Run implements iface.Runner.
func (Direct) Run(*iface.Opts) error { return nil }

// Embedded gets the method from an embedded struct.
type Embedded struct{ iface.Base }

// Wrapped gets the method from an embedded interface.
type Wrapped struct{ iface.Runner }
