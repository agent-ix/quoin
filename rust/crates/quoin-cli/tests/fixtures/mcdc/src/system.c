#include <sys/wait.h>
int both(int a, int b) {
  if (WIFEXITED(a) && b > 0) {
    return 1;
  }
  return 0;
}
