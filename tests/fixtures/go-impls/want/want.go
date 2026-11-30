// Package want declares an interface over another package's type.
package want

import "example.com/impls/store"

// Getter is satisfied by store.Store.
type Getter interface {
	Get() *store.Item
}
