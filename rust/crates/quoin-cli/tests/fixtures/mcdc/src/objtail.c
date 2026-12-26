#define A_AND (a > 0) &&
int both(int a, int b) {
  if (A_AND (b > 0)) {
    return 1;
  }
  return 0;
}
