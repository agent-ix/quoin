/-
SPDX-License-Identifier: AGPL-3.0-or-later
Copyright (C) 2026 Agent-IX
-/

import IxTraceLean

open Lean System

private def fail (message : String) : IO α :=
  throw (IO.userError message)

private def nameJson (name : Name) : Json :=
  .arr (name.components.toArray.map fun component =>
    match component with
    | .str _ value => Json.mkObj [("kind", toJson "string"), ("value", toJson value)]
    | .num _ value => Json.mkObj [("kind", toJson "number"), ("value", toJson (toString value))]
    | .anonymous => .null)

private def bindingJson (binding : IxTraceLean.Binding) : Json :=
  Json.mkObj <| [("theorem", nameJson binding.theoremName), ("criterion_id", toJson binding.criterionId)] ++
    binding.line.toList.map (fun line => ("line", toJson line))

private def moduleJson (label path artifact : String) : IO Json := do
  let name := label.toName
  let observed ← IO.FS.realPath (← findOLean name)
  unless observed.toString == artifact do
    fail s!"'{label}' is shadowed on the Lean search path"
  let env ← importModules #[{ module := name }] {}
  let bindings ← match IxTraceLean.bindingsForModule env name with
    | .ok bindings => pure bindings
    | .error message => fail message
  let bindings := bindings.qsort fun a b =>
    if a.theoremName == b.theoremName then a.criterionId < b.criterionId
    else Name.quickLt a.theoremName b.theoremName
  return Json.mkObj [("module", toJson label), ("path", toJson path),
    ("bindings", .arr (bindings.map bindingJson))]

private def inventory (args : List String) (modules : Array Json) : IO (Array Json) := do
  match args with
  | [] => return modules
  | label :: path :: artifact :: rest =>
    inventory rest (modules.push (← moduleJson label path artifact))
  | _ => fail "expected a module name, source path, and artifact path"

def main (args : List String) : IO UInt32 := do
  let revision :: searchPath :: library :: modules := args | return 2
  initSearchPath (← findSysroot) (SearchPath.parse searchPath)
  let actual ← IO.FS.realPath (← findOLean `IxTraceLean)
  unless actual.toString == library do
    fail "the reviewed IxTraceLean library is shadowed on the Lean search path"
  let manifest := Json.mkObj [
    ("schema", toJson "ix-trace-lean.bindings/v1"),
    ("revision", toJson revision),
    ("toolchain", Json.mkObj [("version", toJson Lean.versionString), ("commit", toJson Lean.githash)]),
    ("modules", .arr (← inventory modules #[]))]
  IO.println manifest.compress
  return 0
