#define AND_B(x) && (x) > 0
int both(int a, int b) {
  if (a > 0 AND_B(b)) {
    return 1;
  }
  return 0;
}
