module gosanja/adapters/go

go 1.26.0

require (
	github.com/dlclark/regexp2 v1.11.0
	github.com/santhosh-tekuri/jsonschema/v6 v6.0.2
	github.com/scip-code/scip-go v0.2.10
	github.com/scip-code/scip/bindings/go/scip v0.10.0
	golang.org/x/tools v0.53.0
	google.golang.org/protobuf v1.36.12
)

require (
	golang.org/x/mod v0.43.0 // indirect
	golang.org/x/sync v0.25.0 // indirect
)

require (
	github.com/sourcegraph/beaut v0.0.0-20240611013027-627e4c25335a // indirect
	golang.org/x/text v0.14.0 // indirect
)

replace github.com/scip-code/scip-go v0.2.10 => ./indexer/scip-go
