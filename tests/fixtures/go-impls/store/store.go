// Package store implements want.Getter without importing package want.
package store

// Item is the type the interface's signature names.
type Item struct{}

// Store satisfies want.Getter.
type Store struct{}

// Get returns an item.
func (Store) Get() *Item { return nil }
