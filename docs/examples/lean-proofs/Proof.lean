import IxTraceLean

namespace Demo

@[formalizes "FR-001-AC-1"]
theorem reverse_empty : List.reverse ([] : List Nat) = [] := rfl

end Demo
