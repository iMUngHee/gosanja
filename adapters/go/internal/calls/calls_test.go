package calls

import (
	"testing"

	"gosanja/adapters/go/internal/contract"
)

func TestRecordComparesCallsWithTheLine(t *testing.T) {
	caller, callee := &declaration{}, &declaration{}
	line := place{file: "shapes.go", line: 4}
	first, second := &callSite{caller: caller, col: 8}, &callSite{caller: caller, col: 17}
	cases := []struct {
		name    string
		counts  map[string]int // by instance
		columns []uint32       // none for a row without a column
		rows    int
		skipped bool
	}{
		{name: "one for each", counts: map[string]int{"a": 2}, columns: []uint32{8, 17}, rows: 2},
		{name: "fewer", counts: map[string]int{"a": 1}, rows: 1},
		{name: "more", counts: map[string]int{"a": 3}, skipped: true},
		{name: "fewer in one instance", counts: map[string]int{"a": 1, "b": 2}, columns: []uint32{8, 17}, rows: 2},
		{name: "more in one instance", counts: map[string]int{"a": 3, "b": 2}, columns: []uint32{8, 17}, rows: 2, skipped: true},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			e := evidence{skipped: map[contract.Skipped]bool{}}
			counts, written := map[observed]int{}, map[observed][]*callSite{}
			for instance, count := range c.counts {
				seen := observed{instance: instance, at: line, callee: callee}
				counts[seen], written[seen] = count, []*callSite{first, second}
			}
			e.record(counts, written)
			if len(e.rows) != c.rows || e.skipped[contract.Skipped{File: "shapes.go", Code: uncorroborated}] != c.skipped {
				t.Fatalf("%d rows, skipped %v", len(e.rows), e.skipped)
			}
			for i, row := range e.rows {
				if c.columns == nil && row.Site.Col != nil || c.columns != nil && *row.Site.Col != c.columns[i] {
					t.Errorf("row %d is at %v", i, row.Site.Col)
				}
			}
		})
	}
}
