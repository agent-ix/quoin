#define IS_A(x) ((x) == 1)
#define IS_B(x) ((x) == 2)
int both(int a, int b) {
  if (IS_A(a) && IS_B(b)) {
    return 1;
  }
  return 0;
}
