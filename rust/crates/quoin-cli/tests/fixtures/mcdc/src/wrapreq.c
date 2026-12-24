#include <vendor.h>
#define REQ(c) do { if (!(c)) return 0; } while (0)
int both(int a, int b) {
  REQ(S_BOTH(a > 0 || b > 0, a < 1 || b < 1));
  return 1;
}
