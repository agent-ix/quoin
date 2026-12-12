module
public import Imported
namespace Sample
public theorem good : True := trivial
public theorem «#x.y» : True := trivial
public theorem «foo✝» : True := trivial
public theorem directSorry : True := by sorry
public theorem usesImportedSorry : True := indirectSorry
public theorem custom : customPick = customPick := rfl
public theorem usesImportedInductive (_ : S9) : True := trivial
public axiom pretend : True
end Sample
