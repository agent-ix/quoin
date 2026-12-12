module
public import Imported
namespace Sample
public theorem good : True := trivial
public theorem standardAxioms (p q : Prop) (iff : p ↔ q) (value : Nonempty p) :
    p = q ∧ p := ⟨propext iff, Classical.choice value⟩
public theorem quotientSound {α : Type} {r : α → α → Prop} {a b : α} (h : r a b) :
    Quot.mk r a = Quot.mk r b := Quot.sound h
public theorem «#x.y» : True := trivial
public theorem «foo✝» : True := trivial
public theorem directSorry : True := by sorry
public theorem usesImportedSorry : True := indirectSorry
public theorem custom : customPick = customPick := rfl
public theorem usesImportedInductive (_ : S9) : True := trivial
public axiom pretend : True
end Sample
