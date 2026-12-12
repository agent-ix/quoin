module
public meta import IxTraceLean
public axiom customPick : Nat
public structure S9 where
  x : Fin (customPick + 1)
@[formalizes "FR-001-AC-1"]
public theorem indirectSorry : True := by sorry
