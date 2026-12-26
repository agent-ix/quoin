#include "limit.h"
int other(int x);
// implements: FR-001-AC-1
static int may(int armed, int closed) { return armed && closed; }
int main(void) {
  return may(1, 1) + may(0, 1) + may(1, 0) + other(0) > 9;
}
