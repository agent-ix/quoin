#define IS_A(x) ((x) > 0)
#define A_AND IS_A(a) &&
int both(int a, int b) {
  if (A_AND (b > 0)) {
    return 1;
  }
  return 0;
}
