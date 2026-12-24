#include <vendor.h>
int both(int a, int b) {
  if (S_BOTH(a > 0 || b > 0, a < 1 || b < 1)) {
    return 1;
  }
  return 0;
}
