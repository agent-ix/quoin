# MC/DC fixtures

The JSON files are unedited output of `llvm-cov export --format=text` over the C files in `src/`.
`dose-llvm18.json`, `dose-llvm19.json`, `dose-llvm20.json`, `macro-llvm19.json` and `operands-llvm19.json` are from upstream clang and
llvm-cov 18, 19 and 20 as Debian packages them (export format 2.0.1). The others are from Apple clang and
llvm-cov 21.0.0 (export format 3.0.1).

Run these from this folder to write the Apple files again:

```sh
B="-fprofile-instr-generate -fcoverage-mapping -fcoverage-compilation-dir=."
export_to() { # program, json, options
  LLVM_PROFILE_FILE="$1.profraw" "./$1" || true
  xcrun llvm-profdata merge -sparse "$1.profraw" -o "$1.profdata"
  xcrun llvm-cov export --format=text $3 "./$1" -instr-profile="$1.profdata" > "$2"
}
for n in dose gate macro operands single; do
  clang -O0 $B -fcoverage-mcdc "src/$n.c" -o "$n" && export_to "$n" "$n.json"
done
export_to dose summary-only.json --summary-only
clang -O0 $B src/dose.c -o nomc && export_to nomc no-mcdc.json

# One file of a program built without MC/DC, and main2.c with it.
for pair in plain:mixed commented:commented aliased:aliased macros:macros halfmacro:halfmacro tailop:tailop headop:headop nested:nested directive:directive system:system separate:separate objtail:objtail objname:objname check:check checkgroups:checkgroups require:require assertarg:assertarg forward:forward assertand:assertand sysboth:sysboth wrapcheck:wrapcheck wrapreq:wrapreq wrapid:wrapid; do
  n=${pair%:*}
  clang $B -isystem src/sys -c "src/$n.c" -o "$n.o"
  clang $B -fcoverage-mcdc -c src/main2.c -o main2.o
  clang -fprofile-instr-generate "$n.o" main2.o -o "${pair#*:}" && export_to "${pair#*:}" "${pair#*:}.json"
done
```

The upstream files come from the same commands with `clang-N`, `llvm-profdata-N` and `llvm-cov-N`.

`unused.json` and `used.json` are `unused.c` and `used.c`, each linked with `other.c`, all built with MC/DC.

`check-measured.json`, `require-measured.json` and `assertand-measured.json` are `check.c`, `require.c` and
`assertand.c` of the loop above built with MC/DC
like `main2.c`. `src/sys/vendor.h` stands for a system header.
