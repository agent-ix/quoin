#define REQUIRE(c) do { if (!(c)) return 0; } while (0)
int both(int a, int b) {
  REQUIRE(a || b);
  return 1;
}
