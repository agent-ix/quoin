/* Decisions whose conditions are all written by macros, one of them nested. */
#define IS_A(x) ((x) == 1)
#define IS_B(x) ((x) == 2)
#define NESTED(x) IS_B(x)

// implements: FR-001-AC-1
static int may(int a, int b) {
  if (IS_A(a) && NESTED(b)) {
    return 1;
  }
  return 0;
}

int main(void) { return may(1, 2) + may(0, 2) + may(1, 0) - 1; }
