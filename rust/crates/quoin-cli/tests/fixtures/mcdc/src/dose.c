/* A dose check, measured with llvm-cov. See README.md. */

// implements: FR-001-AC-1
static int may_deliver(int armed, int door_closed, int override_key) {
  if (armed && (door_closed || override_key)) {
    return 1;
  }
  return 0;
}

// implements: FR-001-AC-2
static int in_range(int dose, int low, int high) {
  return dose >= low && dose <= high;
}

int main(void) {
  int delivered = may_deliver(1, 1, 0) + may_deliver(0, 1, 0) + may_deliver(1, 0, 0);
  int ranged = in_range(5, 1, 9) + in_range(0, 1, 9) + in_range(10, 1, 9);
  return delivered + ranged == 2 ? 0 : 1;
}
