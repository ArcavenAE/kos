// Package iface declares an interface whose method signature names a type of
// this package, which also has an in-package test file.
package iface

// Opts is the type the interface's signature names.
type Opts struct{}

// Runner is implemented in this package and in package use.
type Runner interface {
	Run(o *Opts) error
}

// Base implements Runner; types in package use embed it.
type Base struct{}

// Run implements Runner.
func (Base) Run(*Opts) error { return nil }
