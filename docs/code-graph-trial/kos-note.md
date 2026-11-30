# Using the code graph
A fact store of this checkout is at ${KG}/facts.db (built from this exact commit).
- Files that reference a symbol:   kos facts refs  --db ${KG}/facts.db '<Query>'
- Types that implement an interface: kos facts impls --db ${KG}/facts.db '<Query>'
- Functions that use a symbol:       kos facts callers --db ${KG}/facts.db '<Query>'
- What a function uses:              kos facts callees --db ${KG}/facts.db '<Query>'
- What a change to a symbol touches: kos facts impact --db ${KG}/facts.db '<Query>'
A query is the tail of a symbol name: a type is 'Name#', a method is 'Type#Method().', an interface method is 'Iface#Method.', a package-level const or var is 'Name.'. If the tail is ambiguous the command lists candidates; add the package, as in 'runtime`/Adapter#'. refs prints repo-relative files and may leave out the declaring file. Results are compiler-derived for this commit; treat anything they miss as possible and check if unsure.
