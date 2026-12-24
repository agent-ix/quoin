/* A single-condition decision never taken, and marked code without one. */

// implements: FR-001-AC-1
static int gate(int a, int b, int c) {
  int result = 0;
  if (a && b) {
    result = 1;
  }
  if (c) {
    result += 2;
  }
  do {
    result += 4;
  } while (0);
  switch (result) {
  case 4:
    break;
  default:
    break;
  }
  return result;
}

// implements: FR-001-AC-2
static int twice(int value) { return value * 2; }

#ifdef NEVER_DEFINED
// implements: FR-001-AC-3
static int never(int value) { return value; }
#endif

int main(void) { return twice(gate(1, 1, 0) + gate(0, 1, 0) + gate(1, 0, 0)) - 30; }
