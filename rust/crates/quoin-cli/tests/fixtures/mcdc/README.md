# MC/DC fixtures

The JSON files are unedited output of `xcrun llvm-cov export --format=text` (Apple clang and llvm-cov
21.0.0, export format 3.0.1) over the C files in `src/`. Run these from this folder to write them again:

```sh
B="-fprofile-instr-generate -fcoverage-mapping -fcoverage-compilation-dir=."
clang -O0 $B -fcoverage-mcdc src/dose.c -o dose
LLVM_PROFILE_FILE=dose.profraw ./dose
xcrun llvm-profdata merge -sparse dose.profraw -o dose.profdata
xcrun llvm-cov export --format=text ./dose -instr-profile=dose.profdata > dose.json
xcrun llvm-cov export --format=text --summary-only ./dose -instr-profile=dose.profdata > summary-only.json

clang -O0 $B src/dose.c -o nomc
LLVM_PROFILE_FILE=nomc.profraw ./nomc
xcrun llvm-profdata merge -sparse nomc.profraw -o nomc.profdata
xcrun llvm-cov export --format=text ./nomc -instr-profile=nomc.profdata > no-mcdc.json

# plain.c is built without MC/DC and main2.c with it, in one program.
clang $B -c src/plain.c -o plain.o
clang $B -fcoverage-mcdc -c src/main2.c -o main2.o
clang -fprofile-instr-generate plain.o main2.o -o mixed
LLVM_PROFILE_FILE=mixed.profraw ./mixed || true
xcrun llvm-profdata merge -sparse mixed.profraw -o mixed.profdata
xcrun llvm-cov export --format=text ./mixed -instr-profile=mixed.profdata > mixed.json
```
