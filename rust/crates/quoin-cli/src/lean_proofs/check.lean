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

private def readTheoremName (input : String) : Except String Name := do
  let components ← (← Json.parse input).getArr?
  if components.isEmpty then throw "expected a nonempty Lean name"
  components.foldlM (init := .anonymous) fun parent component => do
    let kind ← component.getObjValAs? String "kind"
    let value ← component.getObjValAs? String "value"
    match kind with
    | "string" =>
      if value.isEmpty then throw "expected a nonempty Lean name component"
      return .str parent value
    | "number" =>
      let some number := value.toNat? | throw "expected a natural Lean name component"
      if toString number != value then throw "expected a canonical Lean name number"
      return .num parent number
    | _ => throw "unknown Lean name component"

private def definingModule (env : Environment) (name : Name) : Option Name :=
  (env.getModuleIdxFor? name).bind fun index => env.allImportedModuleNames[index.toNat]?

private def matchingArtifact (sysroot : System.FilePath) (moduleName : Name) : IO Bool := do
  let builtin := modToFilePath (← getLibDir sysroot) moduleName "olean"
  let observed ← findOLean moduleName
  for level in [OLeanLevel.exported, .server, .private] do
    let pinned ← IO.FS.realPath (level.adjustFileName builtin)
    if !sysroot.components.isPrefixOf pinned.components then
      throw <| IO.userError "pinned axiom artifact escapes the Lean installation"
    if (← IO.FS.realPath (level.adjustFileName observed)) != pinned then
      return false
  return true

private def matchesPinnedAxiom (env pinned : Environment) (sysroot : System.FilePath)
    (name : Name) (expectedName : String) : IO Bool := do
  let canonicalName := expectedName.toName
  let some (.axiomInfo expected) := pinned.checked.get.find? canonicalName
    | throw <| IO.userError "pinned axiom declaration unavailable"
  let some origin := definingModule pinned canonicalName
    | throw <| IO.userError "pinned axiom defining module unavailable"
  let some (.axiomInfo actual) := env.checked.get.find? name | return false
  if name != canonicalName || definingModule env name != some origin ||
      actual.type != expected.type || actual.levelParams != expected.levelParams ||
      actual.isUnsafe != expected.isUnsafe then
    return false
  matchingArtifact sysroot origin

private def inspect (env pinned : Environment) (sysroot : System.FilePath)
    (expectedModule name : Name) (permitted : List String) : IO Json := do
  let some (.thmInfo _) := env.checked.get.find? name | return outcome "not_theorem"
  if definingModule env name != some expectedModule then
    return outcome "wrong_module"
  match collectAxioms env {} [name] {} with
  | .error _ => return outcome "incomplete"
  | .ok axioms =>
    let names := axioms.toArray
    let mut untrustedOrigin := false
    for dependency in names do
      if let some allowed := permitted.find? (· == dependency.toString) then
        unless ← matchesPinnedAxiom env pinned sysroot dependency allowed do
          untrustedOrigin := true
    return Json.mkObj [
      ("outcome", toJson "inspected"),
      ("axioms", toJson (names.map Name.toString)),
      ("untrusted_origin", toJson untrustedOrigin)]

unsafe def main (arguments : List String) : IO UInt32 := do
  let moduleName :: encodedName :: searchPath :: artifact :: permitted := arguments | return 2
  let .ok theoremName := readTheoremName encodedName | return 2
  let moduleName := moduleName.toName
  let sysroot ← IO.FS.realPath (← findSysroot)
  searchPathRef.set (← getBuiltinSearchPath sysroot)
  withImportModules #[{ module := `Init }] {} fun pinned => do
    initSearchPath sysroot (System.SearchPath.parse searchPath)
    let observed ← IO.FS.realPath (← findOLean moduleName)
    if observed.toString != artifact then
      IO.println (outcome "incomplete").compress
      return 0
    withImportModules #[{ module := moduleName }] {} fun env => do
      IO.println (← inspect env pinned sysroot moduleName theoremName permitted).compress
      return 0
