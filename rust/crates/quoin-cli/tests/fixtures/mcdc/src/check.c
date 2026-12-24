#define CHECK(c) if (c)
int both(int a, int b) {
  CHECK(a > 0 && b > 0) {
    return 1;
  }
  return 0;
}
