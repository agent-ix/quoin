import IxTraceLean

open Lean Elab Command

@[formalizes "FR-001-AC-1"]
theorem good : True := trivial

elab "makeNumericTraced" : command => do
  let name := mkIdent (.num `Good 123)
  elabCommand (← `(@[formalizes "FR-001-AC-1"]
    theorem $name:ident : True := True.intro))

makeNumericTraced
