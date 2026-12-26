#define IS_A(x) ((x) == 1)
int both(int a, int b) {
  if (IS_A(a) && b > 0) {
    return 1;
  }
  return 0;
}
