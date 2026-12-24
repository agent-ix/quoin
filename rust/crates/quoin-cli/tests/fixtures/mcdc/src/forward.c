#define CHECK(c) if (c)
#define OUTER(c) CHECK(c)
#define OUTMOST(c) OUTER(c)
int both(int a, int b) {
  OUTMOST(a && b) {
    return 1;
  }
  return 0;
}
