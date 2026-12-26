#include <vendor.h>
#define CHECK(c) if (c)
int both(int a, int b) {
  CHECK(S_BOTH(a > 0 || b > 0, a < 1 || b < 1)) {
    return 1;
  }
  return 0;
}
