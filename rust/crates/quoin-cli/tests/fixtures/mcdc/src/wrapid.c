#include <vendor.h>
#define ID(x) (x)
int both(int a, int b) {
  if (ID(S_BOTH(a > 0 || b > 0, a < 1 || b < 1))) {
    return 1;
  }
  return 0;
}
