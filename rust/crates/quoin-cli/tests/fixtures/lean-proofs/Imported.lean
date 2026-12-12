module
public axiom customPick : Nat
public structure S9 where
  x : Fin (customPick + 1)
public theorem indirectSorry : True := by sorry
