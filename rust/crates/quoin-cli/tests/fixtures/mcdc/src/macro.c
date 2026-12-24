/* A decision that a macro writes, and one of a single condition. */
#define BOTH(x, y) ((x) && (y))

// implements: FR-001-AC-1
static int may(int a, int b, int c) {
  int result = BOTH(a, b);
  if (c) {
    result += 2;
  }
  return result;
}

int main(void) { return may(1, 1, 0) + may(0, 1, 0) + may(1, 0, 0) - 1; }
