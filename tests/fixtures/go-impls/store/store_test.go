package store

import "testing"

// fakeStore satisfies want.Getter from a test file of a package that does not
// import want. The recipe does not find it; check.sh reports it.
type fakeStore struct{}

func (fakeStore) Get() *Item { return nil }

func TestGet(*testing.T) { _ = fakeStore{}.Get() }
