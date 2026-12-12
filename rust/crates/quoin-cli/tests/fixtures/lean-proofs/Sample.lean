module
public meta import IxTraceLean
public import Imported
namespace Sample
@[formalizes "FR-001-AC-1" "FR-001-AC-2"]
public theorem good : True := trivial
@[formalizes "FR-001-AC-1"]
public theorem standardAxioms (p q : Prop) (iff : p ↔ q) (value : Nonempty p) :
    p = q ∧ p := ⟨propext iff, Classical.choice value⟩
@[formalizes "FR-001-AC-1"]
public theorem quotientSound {α : Type} {r : α → α → Prop} {a b : α} (h : r a b) :
    Quot.mk r a = Quot.mk r b := Quot.sound h
@[formalizes "FR-001-AC-1"]
public theorem «#x.y» : True := trivial
@[formalizes "FR-001-AC-1"]
public theorem «foo✝» : True := trivial
@[formalizes "FR-001-AC-1"]
public theorem directSorry : True := by sorry
@[formalizes "FR-001-AC-1"]
public theorem usesImportedSorry : True := indirectSorry
@[formalizes "FR-001-AC-1"]
public theorem custom : customPick = customPick := rfl
@[formalizes "FR-001-AC-1"]
public theorem usesImportedInductive (_ : S9) : True := trivial
public axiom «first
second» : True
@[formalizes "FR-001-AC-1"]
public theorem usesQuotedAxiom : True := «first
second»
public axiom pretend : True
end Sample
