/-
SPDX-License-Identifier: AGPL-3.0-or-later
Copyright (C) 2026 Agent-IX
-/

import Lean
import Lake.Check.Util

open Lean

/-- Traverse the kernel environment, including imported and private bodies. -/
private partial def collectAxioms (env : Environment) (seen : NameSet)
    (pending : List Name) (axioms : NameSet) : Except String NameSet := do
  match pending with
  | [] => return axioms
  | name :: rest =>
    if seen.contains name then
      collectAxioms env seen rest axioms
    else
      let some info := env.checked.get.find? name
        | throw s!"unresolved kernel constant {name}"
      let (_, pending) := (Lake.Check.runForUsedConsts info (fun dependency =>
        modify (dependency :: ·)) : StateM (List Name) Unit).run rest
      let axioms := if let .axiomInfo _ := info then axioms.insert name else axioms
      collectAxioms env (seen.insert name) pending axioms

private def outcome (value : String) : Json :=
  Json.mkObj [("outcome", toJson value)]

private def inspect (env : Environment) (expectedModule : Name) (qualifiedName : String) :
    Json :=
  let declarations := env.constants.map₁.toList.filter (fun (name, _) =>
    name.toString == qualifiedName)
  match declarations with
  | [(name, .thmInfo _)] =>
    if (env.getModuleIdxFor? name).bind (fun index =>
        env.allImportedModuleNames[index.toNat]?) != some expectedModule then
      outcome "wrong_module"
    else
      match collectAxioms env {} [name] {} with
      | .error _ => outcome "incomplete"
      | .ok axioms =>
        Json.mkObj [
          ("outcome", toJson "inspected"),
          ("axioms", toJson (axioms.toArray.map Name.toString))]
  | _ => outcome "not_theorem"

unsafe def main (arguments : List String) : IO UInt32 := do
  let [moduleName, qualifiedName, searchPath, artifact] := arguments | return 2
  let moduleName := moduleName.toName
  initSearchPath (← findSysroot) (System.SearchPath.parse searchPath)
  let observed ← IO.FS.realPath (← findOLean moduleName)
  if observed.toString != artifact then
    IO.println (outcome "incomplete").compress
    return 0
  withImportModules #[{ module := moduleName }] {} fun env => do
    IO.println (inspect env moduleName qualifiedName).compress
    return 0
