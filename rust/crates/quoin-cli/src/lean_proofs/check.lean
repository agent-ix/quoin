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

private def parseName (env : Environment) (input : String) : Option Name :=
  let context := Parser.mkInputContext input "<proof-name>"
  let parsed := Parser.rawIdentNoAntiquot.fn.run context
    { env, options := {} } (Parser.getTokenTable env) (Parser.mkParserState input)
  if !parsed.allErrors.isEmpty || !context.atEnd parsed.pos then
    none
  else
    match parsed.stxStack.back with
    | .ident _ raw name _ => if raw.toString == input then some name else none
    | _ => none

private def inspect (env : Environment) (expectedModule : Name) (qualifiedName : String) :
    Json := Id.run do
  let some name := parseName env qualifiedName | return outcome "not_theorem"
  let some (.thmInfo _) := env.checked.get.find? name | return outcome "not_theorem"
  if (env.getModuleIdxFor? name).bind (fun index =>
      env.allImportedModuleNames[index.toNat]?) != some expectedModule then
    return outcome "wrong_module"
  match collectAxioms env {} [name] {} with
  | .error _ => return outcome "incomplete"
  | .ok axioms =>
    return Json.mkObj [
      ("outcome", toJson "inspected"),
      ("axioms", toJson (axioms.toArray.map Name.toString))]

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
